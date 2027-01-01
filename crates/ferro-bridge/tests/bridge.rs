//! Other programs use the files of a real SSH server through Ferro.
#![allow(clippy::unwrap_used, missing_docs)]

#[path = "../../ferro-remote/tests/common/mod.rs"]
mod common;

use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;

use common::Server;
use ferro_bridge::Sharing;
use ferro_remote::Connection;

struct Answer {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Answer {
    fn text(&self) -> String {
        String::from_utf8(self.body.clone()).unwrap()
    }
}

/// Sends one request exactly as it is written.
fn send(port: u16, request: &[u8]) -> Answer {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.write_all(request).unwrap();
    let mut bytes = Vec::new();
    // A refused program is cut off, which is an error on some systems.
    let _ = stream.read_to_end(&mut bytes);
    let end =
        bytes.windows(4).position(|four| four == b"\r\n\r\n").map_or(bytes.len(), |at| at + 4);
    let head = String::from_utf8(bytes[..end].to_vec()).unwrap();
    let status = head.split(' ').nth(1).map_or(0, |status| status.parse().unwrap());
    Answer { status, head, body: bytes[end..].to_vec() }
}

struct Test {
    server: Server,
    connection: Arc<Connection>,
    sharing: Arc<Sharing>,
    state: PathBuf,
    port: u16,
    /// The address of the home folder of the server.
    base: String,
}

impl Test {
    fn new() -> Self {
        let server = Server::start();
        let connection = server.open();
        let state = server.path("state");
        fs::create_dir(&state).unwrap();
        let sharing = Sharing::new(&state);
        assert!(!state.join("bridge").exists(), "it does nothing before it is used");
        sharing.share_server(&connection).unwrap();
        let note = Self::read_note(&state).unwrap();
        let after = |name: &str| note.split(&format!("\"{name}\":")).nth(1).unwrap().to_string();
        let port = after("port").split(',').next().unwrap().parse().unwrap();
        let share = after("path").split('"').nth(1).unwrap().to_string();
        let home = Connection::write_path(connection.home()).unwrap();
        Self { server, connection, sharing, state, port, base: format!("{share}{home}") }
    }

    fn read_note(state: &std::path::Path) -> Option<String> {
        fs::read_to_string(state.join(format!("bridge/{}.json", std::process::id()))).ok()
    }

    fn ask(&self, method: &str, path: &str, head: &str, body: &[u8]) -> Answer {
        let port = self.port;
        let length = body.len();
        let head = head.replace("BASE", &self.base);
        let mut request = format!(
            "{method} {}{path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: {length}\r\n\
             Connection: close\r\n{head}\r\n",
            self.base
        )
        .into_bytes();
        request.extend(body);
        send(port, &request)
    }

    fn get(&self, path: &str) -> Answer {
        self.ask("GET", path, "", b"")
    }

    fn file(&self, name: &str) -> PathBuf {
        self.server.path("home").join(name)
    }
}

/// Scenario: Open a folder in VS Code
/// Scenario: Save in VS Code
#[test]
fn files() {
    let test = Test::new();
    fs::write(test.file("a b.txt"), "old").unwrap();
    fs::create_dir(test.file("sub")).unwrap();
    let list = test.get("?list").text();
    assert!(list.contains("{\"name\":\"a b.txt\",\"type\":\"file\",\"size\":3,"), "{list}");
    assert!(list.contains("{\"name\":\"sub\",\"type\":\"folder\","), "{list}");
    assert!(test.get("/sub?stat").text().starts_with("{\"type\":\"folder\""));
    assert_eq!(test.get("/a%20b.txt").text(), "old");
    assert_eq!(test.get("/gone").status, 404);
    assert_eq!(test.get("/sub").status, 405);

    assert_eq!(test.ask("PUT", "/a%20b.txt", "If-Match: *\r\n", b"new").status, 204);
    assert_eq!(fs::read(test.file("a b.txt")).unwrap(), b"new");
    assert_eq!(test.ask("PUT", "/a%20b.txt", "If-None-Match: *\r\n", b"x").status, 412);
    assert_eq!(test.ask("PUT", "/gone.txt", "If-Match: *\r\n", b"x").status, 412);
    let large: Vec<u8> = (0..3_000_000u32).flat_map(u32::to_le_bytes).collect();
    assert_eq!(test.ask("PUT", "/sub/large", "", &large).status, 201);
    assert!(fs::read(test.file("sub/large")).unwrap() == large);
    assert!(test.get("/sub/large").body == large);
    assert!(!test.file("gone.txt").exists());
    // Nothing else stays anywhere.
    assert_eq!(fs::read_dir(test.file("sub")).unwrap().count(), 1);
    assert_eq!(fs::read_dir(test.state.join("bridge")).unwrap().count(), 1);
}

/// Scenario: The sender breaks off
#[test]
fn half_content() {
    let test = Test::new();
    fs::write(test.file("a"), "old").unwrap();
    let path = format!("PUT {}/a HTTP/1.1\r\nHost: localhost:{}\r\n", test.base, test.port);
    let mut stream = TcpStream::connect(("127.0.0.1", test.port)).unwrap();
    write!(stream, "{path}Content-Length: 10\r\n\r\nnew").unwrap();
    stream.shutdown(std::net::Shutdown::Write).unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 400 "), "{answer}");
    assert!(send(test.port, format!("{path}Connection: close\r\n\r\n").as_bytes()).status == 411);
    assert_eq!(fs::read(test.file("a")).unwrap(), b"old");
}

/// Scenario: Jump in a video
/// Scenario: Look at a picture of a server
#[test]
fn views() {
    let test = Test::new();
    fs::write(test.file("film ż.mp4"), "0123456789").unwrap();
    fs::write(test.file("other"), "secret").unwrap();
    let path = test.connection.home().join("film ż.mp4");
    let address = test.sharing.show_file(&test.connection, &path).unwrap();
    let path = address.strip_prefix(&format!("http://127.0.0.1:{}", test.port)).unwrap();
    let ask = |method: &str, path: &str, head: &str| {
        let host = format!("Host: 127.0.0.1:{}\r\nConnection: close\r\n", test.port);
        send(test.port, format!("{method} {path} HTTP/1.1\r\n{host}{head}\r\n").as_bytes())
    };
    let whole = ask("GET", path, "");
    assert_eq!((whole.status, whole.text().as_str()), (200, "0123456789"));
    for word in ["Content-Type: video/mp4", "nosniff", "sandbox", "Accept-Ranges: bytes"] {
        assert!(whole.head.contains(word), "{}", whole.head);
    }
    let part = ask("GET", path, "Range: bytes=4-6\r\n");
    assert_eq!((part.status, part.text().as_str()), (206, "456"));
    assert!(part.head.contains("Content-Range: bytes 4-6/10"));
    assert_eq!(ask("GET", path, "Range: bytes=10-\r\n").status, 416);
    let head = ask("HEAD", path, "");
    assert!(head.head.contains("Content-Length: 10") && head.body.is_empty());
    // The address is good for this file and for reading only.
    assert_eq!(ask("PUT", path, "Content-Length: 0\r\n").status, 405);
    assert_eq!(ask("DELETE", path, "").status, 405);
    let wrong = path.replacen("/view/", "/view/0", 1);
    assert_eq!(ask("GET", &wrong, "").status, 404);
    let again = test.ask("POST", "/other?view", "", b"").text();
    assert!(again.starts_with("{\"url\":\"http://127.0.0.1:"), "{again}");
}

/// Scenario: Use the drive
#[test]
fn drive() {
    let test = Test::new();
    fs::create_dir(test.file("sub")).unwrap();
    fs::write(test.file("sub/&ż.txt"), "text").unwrap();
    let options = test.ask("OPTIONS", "", "", b"");
    assert!(options.head.contains("DAV: 1, 2"));
    let all = test.ask("PROPFIND", "/sub", "Depth: 1\r\n", b"");
    let text = all.text();
    assert_eq!((all.status, text.matches("<D:response>").count()), (207, 2));
    assert!(text.contains("/sub/%26%C5%BC.txt</D:href>"), "{text}");
    assert!(text.contains("<D:displayname>&amp;ż.txt</D:displayname>"), "{text}");
    assert!(text.contains("<D:getcontentlength>4</D:getcontentlength>"), "{text}");
    let one = test.ask("PROPFIND", "/sub", "Depth: 0\r\n", b"").text();
    assert_eq!(one.matches("<D:response>").count(), 1);

    assert_eq!(test.ask("MKCOL", "/new", "", b"").status, 201);
    assert_eq!(test.ask("MKCOL", "/new", "", b"").status, 405);
    assert_eq!(test.ask("MKCOL", "/gone/new", "", b"").status, 409);
    let to = "Destination: http://127.0.0.1:1BASE/new/b\r\n";
    assert_eq!(test.ask("MOVE", "/sub/%26%C5%BC.txt", to, b"").status, 201);
    assert_eq!(fs::read(test.file("new/b")).unwrap(), b"text");
    assert_eq!(test.ask("COPY", "/new/b", "Destination: BASE/c\r\n", b"").status, 201);
    fs::write(test.file("c"), "other").unwrap();
    let careful = "Destination: BASE/c\r\nOverwrite: F\r\n";
    assert_eq!(test.ask("MOVE", "/new/b", careful, b"").status, 412);
    assert_eq!(fs::read(test.file("c")).unwrap(), b"other");
    assert_eq!(test.ask("MOVE", "/new/b", "Destination: BASE/c\r\n", b"").status, 204);
    assert_eq!(fs::read(test.file("c")).unwrap(), b"text");
    // A file never takes the place of a folder with its content.
    assert_eq!(test.ask("MOVE", "/c", "Destination: BASE/new\r\n", b"").status, 409);
    for outside in ["/elsewhere/c", "BASE/../c", "BASE/%2e%2e/c", "http://127.0.0.1:1"] {
        let to = format!("Destination: {outside}\r\n");
        assert_eq!(test.ask("MOVE", "/c", &to, b"").status, 403, "{outside}");
    }

    let lock = test.ask("LOCK", "/locked", "", b"");
    assert!(lock.status == 201 && lock.head.contains("Lock-Token: <opaquelocktoken:"));
    assert_eq!(test.ask("UNLOCK", "/locked", "", b"").status, 204);
    assert_eq!(test.ask("PROPPATCH", "/locked", "", b"<x/>").status, 207);
    fs::write(test.file("new/inside"), "").unwrap();
    assert_eq!(test.ask("DELETE", "/new", "", b"").status, 204);
    assert!(!test.file("new").exists());
    assert_eq!(test.ask("DELETE", "/new", "", b"").status, 404);
    assert!(test.file("c").exists());
}

/// Scenario: A web page tries
/// Scenario: Close the connection
#[test]
fn strangers() {
    let test = Test::new();
    fs::write(test.file("a"), "a").unwrap();
    let (port, path) = (test.port, format!("{}/a", test.base));
    let ask = |path: &str, head: &str| {
        send(port, format!("GET {path} HTTP/1.1\r\nConnection: close\r\n{head}\r\n").as_bytes())
    };
    let host = format!("Host: localhost:{port}\r\n");
    assert_eq!(ask(&path, &host).status, 200);
    assert_eq!(ask(&path, "").status, 403);
    assert_eq!(ask(&path, "Host: evil.example:80\r\n").status, 403);
    assert_eq!(ask(&path, &format!("Host: evil.example:{port}\r\n")).status, 403);
    assert_eq!(ask(&path, &format!("{host}Origin: https://evil.example\r\n")).status, 403);
    let wrong = format!("/0{}", &path[2..]);
    assert_eq!(ask(&wrong, &host).status, if wrong == path { 200 } else { 404 });
    for wrong in ["/", "/view", "/view/", &format!("{}/../..", test.base)] {
        assert!(matches!(ask(wrong, &host).status, 403 | 404), "{wrong}");
    }
    assert_eq!(send(port, b"nonsense\r\n\r\n").status, 400);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: PathBuf| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(test.state.join("bridge")), 0o700);
        let note = test.state.join(format!("bridge/{}.json", std::process::id()));
        assert_eq!(mode(note), 0o600);
    }

    test.sharing.forget(&test.connection);
    assert_eq!(ask(&path, &host).status, 404);
    assert!(Test::read_note(&test.state).unwrap().contains("\"servers\":[]"));
    test.sharing.close();
    assert!(Test::read_note(&test.state).is_none());
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
}

/// Scenario: The connection is lost
#[test]
fn lost() {
    let test = Test::new();
    fs::write(test.file("a"), "a").unwrap();
    test.connection.close();
    assert_eq!(test.get("/a").status, 503);
    let again = test.server.open();
    test.sharing.renew(&again);
    assert_eq!(test.get("/a").text(), "a");
}
