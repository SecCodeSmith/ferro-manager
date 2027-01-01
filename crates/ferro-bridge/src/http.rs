//! The small part of HTTP/1.1 that programs on the same computer need.

use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

/// More is no request of a program that means well.
const LONGEST_HEAD: u64 = 32 * 1024;
/// A rest of a body up to this size is read, so that the connection can be used again.
const SMALL_REST: u64 = 256 * 1024;
/// Large blocks keep a server that is far away busy.
const BLOCK: usize = 256 * 1024;
/// A connection that nobody uses ends.
const LONGEST_SILENCE: Duration = Duration::from_secs(120);
/// A paused video does not read for a while. Afterwards the player asks again.
const LONGEST_PAUSE: Duration = Duration::from_secs(600);

/// The first part of a request.
#[derive(Debug, Default)]
pub struct Head {
    pub method: String,
    /// The path as it was sent, without the query.
    pub path: String,
    pub query: String,
    fields: Vec<(String, String)>,
}

fn refuse(text: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, text)
}

impl Head {
    /// Nothing if the other side has closed the connection.
    fn read(from: &mut impl BufRead) -> io::Result<Option<Self>> {
        let mut from = from.take(LONGEST_HEAD);
        let mut read_line = || -> io::Result<Option<String>> {
            let mut line = Vec::new();
            from.read_until(b'\n', &mut line)?;
            if line.is_empty() {
                return Ok(None);
            }
            if line.pop() != Some(b'\n') {
                return Err(refuse("the request is too long or broke off"));
            }
            line.pop_if(|last| *last == b'\r');
            String::from_utf8(line).map(Some).map_err(|_| refuse("the request is not text"))
        };
        let Some(first) = read_line()? else { return Ok(None) };
        let mut words = first.split(' ');
        let (Some(method), Some(target), Some("HTTP/1.1" | "HTTP/1.0"), None) =
            (words.next(), words.next(), words.next(), words.next())
        else {
            return Err(refuse("the request is not HTTP"));
        };
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let mut head = Self {
            method: method.into(),
            path: path.into(),
            query: query.into(),
            fields: Vec::new(),
        };
        loop {
            let line = read_line()?.ok_or_else(|| refuse("the request broke off"))?;
            if line.is_empty() {
                return Ok(Some(head));
            }
            let (name, value) =
                line.split_once(':').ok_or_else(|| refuse("a header has no value"))?;
            head.fields.push((name.to_ascii_lowercase(), value.trim().into()));
        }
    }

    /// The value of a header. Its name is written in small letters.
    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields.iter().find(|(other, _)| other == name).map(|(_, value)| value.as_str())
    }

    #[cfg(test)]
    pub fn set(&mut self, name: &str, value: &str) {
        self.fields.push((name.into(), value.into()));
    }

    fn has(&self, name: &str, word: &str) -> bool {
        self.field(name).is_some_and(|value| value.eq_ignore_ascii_case(word))
    }
}

/// How much of a body is still there.
enum Rest {
    Length(u64),
    /// Parts with their own length. Nothing after the last one.
    Parts(Option<u64>),
}

/// What follows the head.
pub struct Body<'a> {
    from: &'a mut dyn BufRead,
    rest: Rest,
    /// The other side waits for a word before it sends.
    asks: Option<&'a mut dyn Write>,
}

impl<'a> Body<'a> {
    fn new(head: &Head, from: &'a mut dyn BufRead, to: &'a mut dyn Write) -> io::Result<Self> {
        let rest = match (head.field("content-length"), head.field("transfer-encoding")) {
            (None, None) => Rest::Length(0),
            (Some(length), None) => {
                Rest::Length(length.parse().map_err(|_| refuse("the length is no number"))?)
            }
            (None, Some(way)) if way.eq_ignore_ascii_case("chunked") => Rest::Parts(Some(0)),
            _ => return Err(refuse("the length is not clear")),
        };
        Ok(Self { from, rest, asks: head.has("expect", "100-continue").then_some(to) })
    }

    /// Reads a small rest. Returns whether the next request can follow.
    fn finish(&mut self) -> bool {
        if matches!(self.rest, Rest::Length(0) | Rest::Parts(None)) {
            return true;
        }
        if self.asks.is_some() {
            return false;
        }
        let read = io::copy(&mut self.by_ref().take(SMALL_REST), &mut io::sink());
        read.is_ok() && matches!(self.rest, Rest::Length(0) | Rest::Parts(None))
    }

    fn read_part_line(&mut self) -> io::Result<String> {
        let mut line = String::new();
        (&mut self.from).take(1024).read_line(&mut line)?;
        match line.strip_suffix('\n') {
            Some(line) => Ok(line.trim_end_matches('\r').into()),
            None => Err(ErrorKind::UnexpectedEof.into()),
        }
    }

    /// The length of the next part.
    fn start_part(&mut self) -> io::Result<u64> {
        let line = self.read_part_line()?;
        let length = line.split(';').next().unwrap_or_default().trim();
        let length = u64::from_str_radix(length, 16).map_err(|_| refuse("a part has no length"))?;
        // Headers can follow the last part.
        while length == 0 && !self.read_part_line()?.is_empty() {}
        Ok(length)
    }
}

impl Read for Body<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        if let Some(to) = self.asks.take() {
            to.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
            to.flush()?;
        }
        if let Rest::Parts(Some(0)) = self.rest {
            let length = self.start_part()?;
            self.rest = Rest::Parts((length > 0).then_some(length));
        }
        let (Rest::Length(left) | Rest::Parts(Some(left))) = self.rest else { return Ok(0) };
        if left == 0 {
            return Ok(0);
        }
        let most = usize::try_from(left).unwrap_or(usize::MAX).min(buffer.len());
        let length = self.from.read(&mut buffer[..most])?;
        if length == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        let left = left - length as u64;
        self.rest = match self.rest {
            Rest::Length(_) => Rest::Length(left),
            Rest::Parts(_) => {
                if left == 0 && !self.read_part_line()?.is_empty() {
                    return Err(refuse("a part is too long"));
                }
                Rest::Parts(Some(left))
            }
        };
        Ok(length)
    }
}

pub enum Content {
    Text(String),
    /// Exactly this many bytes.
    Stream(Box<dyn Read>, u64),
}

pub struct Reply {
    pub status: u16,
    pub fields: Vec<(&'static str, String)>,
    pub content: Content,
}

impl Reply {
    pub fn new(status: u16) -> Self {
        Self { status, fields: Vec::new(), content: Content::Text(String::new()) }
    }

    pub fn text(status: u16, kind: &str, text: String) -> Self {
        Self { content: Content::Text(text), ..Self::new(status) }.with("Content-Type", kind)
    }

    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.fields.push((name, value.into()));
        self
    }

    fn send(self, to: &mut dyn Write, only_head: bool, goes_on: bool) -> io::Result<()> {
        let length = match &self.content {
            Content::Text(text) => text.len() as u64,
            Content::Stream(_, length) => *length,
        };
        let mut head = format!("HTTP/1.1 {} {}\r\n", self.status, name_status(self.status));
        for (name, value) in &self.fields {
            head += &format!("{name}: {value}\r\n");
        }
        if self.status != 204 {
            head += &format!("Content-Length: {length}\r\n");
        }
        head += if goes_on { "\r\n" } else { "Connection: close\r\n\r\n" };
        match self.content {
            Content::Text(text) => {
                if !only_head && self.status != 204 {
                    head += &text;
                }
                to.write_all(head.as_bytes())
            }
            Content::Stream(mut from, mut left) => {
                to.write_all(head.as_bytes())?;
                let mut block = vec![0; if only_head { 0 } else { BLOCK }];
                while left > 0 && !only_head {
                    let most = usize::try_from(left).unwrap_or(BLOCK).min(BLOCK);
                    let length = from.read(&mut block[..most])?;
                    if length == 0 {
                        // The connection ends here, so the other side knows that bytes are missing.
                        return Err(ErrorKind::UnexpectedEof.into());
                    }
                    to.write_all(&block[..length])?;
                    left -= length as u64;
                }
                Ok(())
            }
        }
    }
}

fn name_status(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        206 => "Partial Content",
        207 => "Multi-Status",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        411 => "Length Required",
        412 => "Precondition Failed",
        416 => "Range Not Satisfiable",
        503 => "Service Unavailable",
        507 => "Insufficient Storage",
        _ => "Error",
    }
}

/// Answers the requests of one connection until it ends.
pub fn serve(
    stream: &TcpStream,
    mut answer: impl FnMut(&Head, &mut Body<'_>) -> Reply,
) -> io::Result<()> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(LONGEST_SILENCE))?;
    stream.set_write_timeout(Some(LONGEST_PAUSE))?;
    let (mut from, mut to) = (BufReader::new(stream), stream);
    loop {
        let head = match Head::read(&mut from) {
            Ok(Some(head)) => head,
            Ok(None) => return Ok(()),
            Err(e) => {
                if e.kind() == ErrorKind::InvalidData {
                    Reply::text(400, "text/plain", e.to_string()).send(&mut to, false, false)?;
                }
                return Err(e);
            }
        };
        let mut word = stream;
        let (reply, goes_on) = match Body::new(&head, &mut from, &mut word) {
            Ok(mut body) => (answer(&head, &mut body), body.finish()),
            Err(e) => (Reply::text(400, "text/plain", e.to_string()), false),
        };
        let goes_on = goes_on && !head.has("connection", "close");
        reply.send(&mut to, head.method == "HEAD", goes_on)?;
        if !goes_on {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn read_body(head: &str, body: &str) -> (io::Result<String>, String, bool) {
        let (mut from, mut word) = (body.as_bytes(), Vec::new());
        let head = Head::read(&mut format!("PUT /a HTTP/1.1\r\n{head}\r\n\r\n").as_bytes());
        let mut text = String::new();
        let mut body = Body::new(&head.unwrap().unwrap(), &mut from, &mut word).unwrap();
        let result = body.read_to_string(&mut text).map(|_| text);
        let is_finished = body.finish();
        (result, String::from_utf8(word).unwrap(), is_finished)
    }

    #[test]
    fn heads() {
        let read = |text: &str| Head::read(&mut text.as_bytes());
        let head = read("GET /a%20b?list HTTP/1.1\r\nHost: x:1\r\nRange:bytes=1-\r\n\r\n");
        let head = head.unwrap().unwrap();
        assert_eq!((&*head.method, &*head.path, &*head.query), ("GET", "/a%20b", "list"));
        assert_eq!((head.field("host"), head.field("range")), (Some("x:1"), Some("bytes=1-")));
        assert!(read("").unwrap().is_none());
        for wrong in ["GET /\r\n\r\n", "GET / HTTP/2\r\n\r\n", "GET / HTTP/1.1\r\nHost: x", "\0"] {
            assert!(read(wrong).is_err(), "{wrong}");
        }
        assert!(read(&format!("GET /{} HTTP/1.1\r\n\r\n", "a".repeat(40_000))).is_err());
    }

    #[test]
    fn bodies() {
        let (text, word, next) = read_body("Content-Length: 3", "abcd");
        assert_eq!((text.unwrap().as_str(), word.as_str(), next), ("abc", "", true));
        let (text, _, next) = read_body("Content-Length: 5", "abcd");
        assert!(text.is_err() && !next);
        let (text, _, next) =
            read_body("Transfer-Encoding: chunked", "3\r\nabc\r\n2;x=y\r\nde\r\n0\r\nA: b\r\n\r\n");
        assert_eq!((text.unwrap().as_str(), next), ("abcde", true));
        assert!(read_body("Transfer-Encoding: chunked", "3\r\nabc\r\n").0.is_err());
        let (_, word, _) = read_body("Content-Length: 1\r\nExpect: 100-continue", "a");
        assert!(word.starts_with("HTTP/1.1 100 "));
    }
}
