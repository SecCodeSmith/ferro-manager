//! Listens on this computer only, and decides who gets an answer.

use std::io::ErrorKind;
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use ferro_remote::Connection;

use crate::http::{self, Body, Head, Reply};
use crate::words::{encode, is_same_secret, make_secret};
use crate::{dav, sys, view};

/// Browsers and mounted drives open several. More are not needed.
const MOST_CONNECTIONS: usize = 48;
/// The oldest files that were shown are forgotten.
const MOST_VIEWS: usize = 200;

/// A folder of a server with a name in the address.
#[derive(Clone)]
pub struct Share {
    pub name: String,
    pub server: Arc<Connection>,
    pub root: PathBuf,
}

/// One file that a browser or player may read.
#[derive(Clone)]
pub struct View {
    secret: String,
    pub server: Arc<Connection>,
    pub path: PathBuf,
}

pub struct Service {
    pub port: u16,
    /// The first part of every address. It is as good as a password.
    pub token: String,
    /// A private folder for files on their way to a server.
    pub folder: PathBuf,
    shares: Mutex<Vec<Share>>,
    views: Mutex<Vec<View>>,
    connections: AtomicUsize,
    is_closed: AtomicBool,
    listening: Mutex<Option<JoinHandle<()>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Letters that are the same in every address, and no dot at the start.
fn make_share_name(wish: &str) -> String {
    let usable = |c: char| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '-' };
    let name: String = wish.chars().map(usable).take(60).collect();
    match name.trim_matches(['-', '.']) {
        "" => "files".into(),
        name => name.into(),
    }
}

impl Service {
    pub fn start(folder: &Path) -> std::io::Result<Arc<Self>> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let service = Arc::new(Self {
            port: listener.local_addr()?.port(),
            token: make_secret()?,
            folder: folder.into(),
            shares: Mutex::default(),
            views: Mutex::default(),
            connections: AtomicUsize::new(0),
            is_closed: AtomicBool::new(false),
            listening: Mutex::default(),
        });
        let used = Arc::clone(&service);
        let thread = std::thread::Builder::new().name("bridge".into());
        *lock(&service.listening) = Some(thread.spawn(move || used.listen(listener))?);
        Ok(service)
    }

    fn listen(self: &Arc<Self>, listener: TcpListener) {
        loop {
            let accepted = listener.accept();
            if self.is_closed.load(Ordering::SeqCst) {
                return;
            }
            let (stream, peer) = match accepted {
                Ok(accepted) => accepted,
                // The program has too many open files, or the other side was gone at once.
                Err(_) => {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    continue;
                }
            };
            if self.connections.fetch_add(1, Ordering::Relaxed) >= MOST_CONNECTIONS {
                self.connections.fetch_sub(1, Ordering::Relaxed);
                continue;
            }
            let service = Arc::clone(self);
            let answering = std::thread::Builder::new().name("bridge answer".into());
            let started = answering.spawn(move || {
                let used = Used(&service.connections);
                service.serve(&stream, peer);
                drop(used);
            });
            if started.is_err() {
                self.connections.fetch_sub(1, Ordering::Relaxed);
            }
        }
    }

    fn serve(&self, stream: &TcpStream, peer: SocketAddr) {
        // Another person on this computer must not even be able to try.
        if sys::is_from_this_person(peer, self.port) {
            // Nobody is there any more to hear about an error.
            let _ = http::serve(stream, |head, body| self.answer(head, body));
        }
        let _ = stream.shutdown(Shutdown::Both);
    }

    /// Stops listening. Afterwards the port is closed, and nobody gets an answer any more.
    pub fn close(&self) {
        self.is_closed.store(true, Ordering::SeqCst);
        lock(&self.shares).clear();
        lock(&self.views).clear();
        // This wakes the thread that listens.
        let is_awake = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).is_ok();
        if let Some(thread) = lock(&self.listening).take()
            && is_awake
        {
            let _ = thread.join();
        }
    }

    /// Web pages can send requests too. They know neither the names nor can they hide themselves.
    fn is_from_web_page(&self, head: &Head) -> bool {
        let host = head.field("host").and_then(|host| host.rsplit_once(':'));
        let is_host = host.is_some_and(|(name, port)| {
            matches!(name, "127.0.0.1" | "localhost") && port.parse() == Ok(self.port)
        });
        !is_host || head.field("origin").is_some()
    }

    fn answer(&self, head: &Head, body: &mut Body<'_>) -> Reply {
        if self.is_from_web_page(head) {
            return Reply::new(403);
        }
        let mut parts = head.path.trim_start_matches('/').splitn(3, '/');
        let (first, second, rest) = (parts.next(), parts.next(), parts.next().unwrap_or(""));
        match (first.unwrap_or(""), second.unwrap_or("")) {
            ("view", secret) => match self.find_view(secret) {
                Some(found) => view::answer(&found, head),
                None => Reply::new(404),
            },
            (token, name) if is_same_secret(token, &self.token) => match self.find_share(name) {
                Some(share) => dav::answer(self, &share, rest, head, body),
                // A program only asks whether Ferro is still there.
                None if name.is_empty() => Reply::new(204),
                None => Reply::new(404),
            },
            _ => Reply::new(404),
        }
    }

    fn find_share(&self, name: &str) -> Option<Share> {
        lock(&self.shares).iter().find(|share| share.name == name).cloned()
    }

    fn find_view(&self, secret: &str) -> Option<View> {
        lock(&self.views).iter().find(|view| is_same_secret(&view.secret, secret)).cloned()
    }

    /// The path of a share in every address.
    pub fn write_base(&self, share: &str) -> String {
        format!("/{}/{share}", self.token)
    }

    /// Makes a folder available and returns its name. The same folder keeps its name.
    pub fn add_share(&self, wish: &str, server: &Arc<Connection>, root: &Path) -> String {
        let mut shares = lock(&self.shares);
        let address = server.profile().address();
        let same =
            |share: &&mut Share| share.root == root && share.server.profile().address() == address;
        if let Some(share) = shares.iter_mut().find(same) {
            share.server = Arc::clone(server);
            return share.name.clone();
        }
        let wish = make_share_name(wish);
        let names = (1..).map(|n| if n == 1 { wish.clone() } else { format!("{wish}-{n}") });
        let is_free = |name: &String| shares.iter().all(|share| share.name != *name);
        let name = { names }.find(is_free).unwrap_or_default();
        shares.push(Share { name: name.clone(), server: Arc::clone(server), root: root.into() });
        name
    }

    /// Uses a new connection for everything that came from the same server.
    pub fn renew(&self, server: &Arc<Connection>) {
        let address = server.profile().address();
        let is_same = |other: &Arc<Connection>| other.profile().address() == address;
        let mut shares = lock(&self.shares);
        let shares = shares.iter_mut().map(|share| &mut share.server);
        let mut views = lock(&self.views);
        let all = shares.chain(views.iter_mut().map(|view| &mut view.server));
        all.filter(|other| is_same(other)).for_each(|old| *old = Arc::clone(server));
    }

    /// Forgets everything of one server.
    pub fn remove(&self, server: &Connection) {
        let address = server.profile().address();
        lock(&self.shares).retain(|share| share.server.profile().address() != address);
        lock(&self.views).retain(|view| view.server.profile().address() != address);
    }

    pub fn remove_share(&self, name: &str) {
        lock(&self.shares).retain(|share| share.name != name);
    }

    /// The address where a browser or player can read one file, and nothing else.
    pub fn add_view(&self, server: &Arc<Connection>, path: &Path) -> std::io::Result<String> {
        let name = path.file_name().and_then(|name| Connection::write_path(name.as_ref()));
        let name = name.ok_or_else(|| {
            std::io::Error::new(ErrorKind::InvalidInput, "its name has unknown characters")
        })?;
        let secret = make_secret()?;
        let address = format!("http://127.0.0.1:{}/view/{secret}/{}", self.port, encode(&name));
        let mut views = lock(&self.views);
        if views.len() >= MOST_VIEWS {
            views.remove(0);
        }
        views.push(View { secret, server: Arc::clone(server), path: path.into() });
        Ok(address)
    }
}

/// Counts down at the end, also after a panic.
struct Used<'a>(&'a AtomicUsize);

impl Drop for Used<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_names() {
        assert_eq!(make_share_name("anna@example.org:22 /srv"), "anna-example.org-22--srv");
        assert_eq!(make_share_name("../"), "files");
        assert_eq!(make_share_name("ż"), "files");
        assert!(make_share_name(&"a".repeat(500)).len() <= 60);
    }
}
