//! A real OpenSSH server for one test.
#![allow(dead_code, missing_docs, clippy::unwrap_used)]

use std::fs;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use ferro_remote::{Connection, Key, Keys, Login, Profile, connect};
use tempfile::TempDir;

pub struct Server {
    pub dir: TempDir,
    pub port: u16,
    child: Child,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

fn user() -> String {
    let output = Command::new("id").arg("-un").output().unwrap();
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

impl Server {
    /// Starts a server. Its only accepted key is `ssh/id_test`, and `home` is its home folder.
    pub fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for name in ["home", "local"] {
            fs::create_dir(root.join(name)).unwrap();
        }
        let hosts = Keys::new(root.join("hosts"));
        hosts.create("ed25519", "", "").unwrap();
        run("ssh-keygen", &["-q", "-t", "ecdsa", "-N", "", "-f", &text(&root.join("hosts/ecdsa"))]);
        let key = Keys::new(root.join("ssh")).create("id_test", "test", "").unwrap();
        fs::write(root.join("allowed"), format!("{}\n", key.public)).unwrap();
        if user() == "root" {
            fs::create_dir_all("/run/sshd").unwrap();
        }
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let at = root.display();
        let config = format!(
            "ListenAddress 127.0.0.1\nPort {port}\nHostKey {at}/hosts/ecdsa\n\
             HostKey {at}/hosts/ed25519\nAuthorizedKeysFile {at}/allowed\nStrictModes no\n\
             PermitRootLogin yes\nPidFile none\nUsePAM no\nPasswordAuthentication yes\n\
             Subsystem sftp internal-sftp\nForceCommand internal-sftp -d {at}/home\n"
        );
        fs::write(root.join("config"), config).unwrap();
        let child = Self::spawn(root, port);
        Self { dir, port, child }
    }

    #[allow(clippy::zombie_processes)] // `stop` waits for it.
    fn spawn(root: &Path, port: u16) -> Child {
        let log = fs::File::create(root.join("log")).unwrap();
        let child = Command::new("/usr/sbin/sshd")
            .args(["-D", "-e", "-f"])
            .arg(root.join("config"))
            .stdin(Stdio::null())
            .stderr(log)
            .spawn()
            .expect("these tests need the package openssh-server");
        for _ in 0..200 {
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                return child;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("sshd: {}", fs::read_to_string(root.join("log")).unwrap());
    }

    /// Stops the server and every session.
    pub fn stop(&mut self) {
        let children = Command::new("pgrep").args(["-P", &self.child.id().to_string()]).output();
        let _ = self.child.kill();
        let _ = self.child.wait();
        for id in String::from_utf8_lossy(&children.unwrap().stdout).split_whitespace() {
            let below = Command::new("pgrep").args(["-P", id]).output().unwrap();
            let below = String::from_utf8_lossy(&below.stdout).into_owned();
            for id in below.split_whitespace().chain([id]) {
                let _ = Command::new("kill").args(["-9", id]).status();
            }
        }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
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

pub fn text(path: &Path) -> String {
    path.to_str().unwrap().to_string()
}

pub fn run(program: &str, args: &[&str]) -> String {
    let output = Command::new(program).args(args).output().unwrap();
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{program} {args:?}: {error}");
    String::from_utf8_lossy(&output.stdout).into_owned()
}
