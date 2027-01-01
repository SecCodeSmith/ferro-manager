//! Sends files, whole or in parts as video players want them.

use std::io::{BufReader, Read};
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use ferro_core::{FileInfo, Kind, Reason};
use ferro_remote::Connection;

use crate::http::{Content, Head, Reply};
use crate::media;
use crate::service::View;

/// Programs on the server side see few, large questions.
const BLOCK: usize = 256 * 1024;

/// The status in HTTP that fits best.
pub fn find_status(reason: &Reason) -> u16 {
    match reason {
        Reason::NotFound => 404,
        Reason::Permission | Reason::Special | Reason::Redirected => 403,
        Reason::Exists | Reason::NotEmpty | Reason::Changed => 409,
        Reason::Full => 507,
        _ => 500,
    }
}

pub fn explain(server: &Connection, reason: &Reason) -> Reply {
    let status = if server.is_lost() { 503 } else { find_status(reason) };
    Reply::text(status, "text/plain; charset=utf-8", reason.to_string())
}

/// Changes whenever the content can have changed.
pub fn make_tag(info: &FileInfo) -> String {
    let time = info.modified.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    format!("\"{:x}-{:x}\"", time.as_secs(), info.size)
}

/// The first byte and the one after the last, from a header like `bytes=0-99`.
///
/// Nothing if the whole file is meant. An error if the file has no such part.
fn read_range(head: &Head, tag: &str, size: u64) -> Result<Option<(u64, u64)>, ()> {
    // A file that has changed is sent from the start.
    if head.field("if-range").is_some_and(|known| known != tag) {
        return Ok(None);
    }
    let range = head.field("range").and_then(|range| range.strip_prefix("bytes="));
    let Some((from, to)) = range.and_then(|range| range.split_once('-')) else { return Ok(None) };
    let (start, end) = match (from.trim().parse::<u64>(), to.trim().parse::<u64>()) {
        (Ok(start), Ok(last)) if start <= last => (start, last.saturating_add(1).min(size)),
        (Ok(start), Err(_)) if to.trim().is_empty() => (start, size),
        (Err(_), Ok(length)) if from.trim().is_empty() && length > 0 => {
            (size.saturating_sub(length), size)
        }
        // Several parts at once, or nonsense.
        _ => return Ok(None),
    };
    if start < size { Ok(Some((start, end))) } else { Err(()) }
}

pub fn send_file(server: &Arc<Connection>, path: &Path, head: &Head) -> Result<Reply, Reason> {
    let info = server.read_details(path)?.ok_or(Reason::NotFound)?.info;
    if info.kind != Kind::File {
        return Err(Reason::Special);
    }
    let tag = make_tag(&info);
    let (status, start, end) = match read_range(head, &tag, info.size) {
        Ok(None) => (200, 0, info.size),
        Ok(Some((start, end))) => (206, start, end),
        Err(()) => {
            return Ok(Reply::new(416).with("Content-Range", format!("bytes */{}", info.size)));
        }
    };
    let length = end - start;
    let content = if head.method == "HEAD" || length == 0 {
        Content::Stream(Box::new(std::io::empty()), length)
    } else {
        let file = server.open_file(path, start)?;
        Content::Stream(Box::new(BufReader::with_capacity(BLOCK, file).take(length)), length)
    };
    let mut reply = Reply { content, ..Reply::new(status) }
        .with("Content-Type", media::find_type(path))
        .with("Accept-Ranges", "bytes")
        .with("Last-Modified", httpdate::fmt_http_date(info.modified))
        .with("ETag", tag)
        .with("Cache-Control", "no-cache")
        .with("X-Content-Type-Options", "nosniff");
    if status == 206 {
        let range = format!("bytes {start}-{}/{}", end - 1, info.size);
        reply = reply.with("Content-Range", range);
    }
    Ok(reply)
}

/// Answers a browser or player that shows one file.
pub fn answer(view: &View, head: &Head) -> Reply {
    if !matches!(head.method.as_str(), "GET" | "HEAD") {
        return Reply::new(405).with("Allow", "GET, HEAD");
    }
    let mut reply = match send_file(&view.server, &view.path, head) {
        Ok(reply) => reply,
        Err(reason) => return explain(&view.server, &reason),
    };
    reply = reply.with("Referrer-Policy", "no-referrer");
    // A picture can contain a program. The viewer for documents does not work in a sandbox.
    if media::find_kind(&view.path) == Some(media::Kind::Document) {
        return reply;
    }
    reply.with(
        "Content-Security-Policy",
        "sandbox; default-src 'none'; img-src 'self'; media-src 'self'; style-src 'unsafe-inline'",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Scenario: Jump in a video
    #[test]
    fn ranges() {
        let read = |range: &str, size| {
            let mut head = Head::default();
            head.set("range", range);
            read_range(&head, "", size)
        };
        assert_eq!(read_range(&Head::default(), "", 10), Ok(None));
        assert_eq!(read("bytes=0-", 10), Ok(Some((0, 10))));
        assert_eq!(read("bytes=2-4", 10), Ok(Some((2, 5))));
        assert_eq!(read("bytes=8-99", 10), Ok(Some((8, 10))));
        assert_eq!(read("bytes=-3", 10), Ok(Some((7, 10))));
        assert_eq!(read("bytes=-30", 10), Ok(Some((0, 10))));
        for wrong in ["bytes=10-", "bytes=0-"] {
            assert_eq!(read(wrong, if wrong == "bytes=0-" { 0 } else { 10 }), Err(()), "{wrong}");
        }
        for other in ["bytes=4-2", "bytes=0-1,4-5", "lines=1-2", "bytes=-", "bytes=-0"] {
            assert_eq!(read(other, 10), Ok(None), "{other}");
        }
    }
}
