//! A real OpenSSH server for one test.
#![allow(dead_code, unused_imports, missing_docs, clippy::unwrap_used)]

#[cfg(unix)]
#[path = "unix.rs"]
mod system;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;

use std::fs;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ferro_remote::{Connection, Key, Keys, Login, Profile, connect};
use tempfile::TempDir;

pub use system::*;

pub struct Server {
    pub dir: TempDir,
    pub port: u16,
    child: Sshd,
}

impl Drop for Server {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("LOG of {}\n{}\nEND", self.port, fs::read_to_string(self.path("log")).unwrap_or_default());
        }
        self.stop();
    }
}

impl Server {
    /// Starts a server. Its only accepted key is `ssh/id_test`, and `home` is its home folder.
    pub fn start() -> Self {
        let dir = make_root();
        let root = dir.path();
        for name in ["home", "local"] {
            fs::create_dir(root.join(name)).unwrap();
        }
        let hosts = Keys::new(root.join("hosts"));
        hosts.create("ed25519", "", "").unwrap();
        run("ssh-keygen", &["-q", "-t", "ecdsa", "-N", "", "-f", &text(&root.join("hosts/ecdsa"))]);
        let key = Keys::new(root.join("ssh")).create("id_test", "test", "").unwrap();
        fs::write(root.join("allowed"), format!("{}\n", key.public)).unwrap();
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let at = there(root);
        let at = at.display();
        let config = format!(
            "ListenAddress 127.0.0.1\nPort {port}\nHostKey {at}/hosts/ecdsa\n\
             HostKey {at}/hosts/ed25519\nAuthorizedKeysFile {at}/allowed\nStrictModes no\n\
             PermitRootLogin yes\nPidFile none\nLogLevel DEBUG2\nUsePAM no\nPasswordAuthentication yes\n\
             Subsystem sftp internal-sftp\nForceCommand internal-sftp -d {at}/home\n"
        );
        fs::write(root.join("config"), config).unwrap();
        let child = Self::spawn(root, port);
        Self { dir, port, child }
    }

    fn spawn(root: &Path, port: u16) -> Sshd {
        let child = Sshd::start(root);
        let at = SocketAddr::from(([127, 0, 0, 1], port));
        let start = Instant::now();
        // Windows needs seconds to say that nobody listens.
        while start.elapsed() < Duration::from_secs(20) {
            if let Ok(mut stream) = TcpStream::connect_timeout(&at, Duration::from_millis(200)) {
                if std::env::var("FERRO_BANNER").is_err() {
                    return child;
                }
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut first = [0; 4];
                match std::io::Read::read_exact(&mut stream, &mut first) {
                    Ok(()) => return child,
                    Err(e) => eprintln!("NO GREETING after {:?}: {e}", start.elapsed()),
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("sshd: {}", fs::read_to_string(root.join("log")).unwrap());
    }

    /// Stops the server and every session.
    pub fn stop(&mut self) {
        self.child.stop();
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// The same path as the server knows it.
    pub fn there(&self, name: &str) -> PathBuf {
        there(&self.path(name))
    }

    pub fn ssh(&self) -> PathBuf {
        self.path("ssh")
    }

    pub fn keys(&self) -> Keys {
        Keys::new(self.ssh())
    }

    pub fn host_key(&self, name: &str) -> Key {
        let keys = Keys::new(self.path("hosts")).list().unwrap();
        keys.into_iter().find(|key| key.name == name).unwrap()
    }

    pub fn profile(&self) -> Profile {
        Profile {
            name: "Test".into(),
            host: "127.0.0.1".into(),
            port: self.port,
            user: user(),
            folder: String::new(),
            login: Login::Key(self.path("ssh/id_test")),
        }
    }

    pub fn open(&self) -> Arc<Connection> {
        let mut handshake = connect(&self.profile(), &self.ssh()).unwrap();
        handshake.accept().unwrap();
        handshake.login("").unwrap()
    }
}

/// A path for a program that `run` starts.
pub fn text(path: &Path) -> String {
    there(path).to_str().unwrap().to_string()
}
