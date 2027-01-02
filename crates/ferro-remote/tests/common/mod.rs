//! A real OpenSSH server for one test.
#![allow(dead_code, unused_imports, missing_docs, clippy::unwrap_used)]

#[cfg(unix)]
#[path = "unix.rs"]
mod system;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;

use std::fs;
use std::net::TcpListener;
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
        // Another test can get the same free port before this server uses it.
        for _ in 0..10 {
            let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
            if let Some(child) = Self::spawn(root, port) {
                return Self { dir, port, child };
            }
        }
        panic!("sshd: {}", fs::read_to_string(root.join("log")).unwrap());
    }

    /// `None` if the port is in use. Only the log tells whether this server is the one that
    /// answers there, and not the server of another test.
    fn spawn(root: &Path, port: u16) -> Option<Sshd> {
        let at = there(root);
        let at = at.display();
        let config = format!(
            "ListenAddress 127.0.0.1\nPort {port}\nHostKey {at}/hosts/ecdsa\n\
             HostKey {at}/hosts/ed25519\nAuthorizedKeysFile {at}/allowed\nStrictModes no\n\
             PermitRootLogin yes\nPidFile none\nUsePAM no\nPasswordAuthentication yes\n\
             Subsystem sftp internal-sftp\nForceCommand internal-sftp -d {at}/home\n"
        );
        fs::write(root.join("config"), config).unwrap();
        let mut child = Sshd::start(root);
        let start = Instant::now();
        // Windows needs seconds to start it.
        while start.elapsed() < Duration::from_secs(20) {
            let log = fs::read_to_string(root.join("log")).unwrap_or_default();
            if log.contains(&format!("Server listening on 127.0.0.1 port {port}")) {
                return Some(child);
            }
            if log.contains("Cannot bind any address") {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        child.stop();
        None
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
