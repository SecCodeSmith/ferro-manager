//! The server runs directly on this computer.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use tempfile::TempDir;

pub use std::os::unix::fs::symlink;

pub struct Sshd(Child);

impl Sshd {
    #[allow(clippy::zombie_processes)] // `stop` waits for it.
    pub fn start(root: &Path) -> Self {
        if user() == "root" {
            fs::create_dir_all("/run/sshd").unwrap();
        }
        let log = fs::File::create(root.join("log")).unwrap();
        let child = Command::new("/usr/sbin/sshd")
            .args(["-D", "-e", "-f"])
            .arg(root.join("config"))
            .stdin(Stdio::null())
            .stderr(log)
            .spawn()
            .expect("these tests need the package openssh-server");
        Self(child)
    }

    /// Stops the server and every session.
    pub fn stop(&mut self) {
        let children = Command::new("pgrep").args(["-P", &self.0.id().to_string()]).output();
        let _ = self.0.kill();
        let _ = self.0.wait();
        for id in String::from_utf8_lossy(&children.unwrap().stdout).split_whitespace() {
            let below = Command::new("pgrep").args(["-P", id]).output().unwrap();
            let below = String::from_utf8_lossy(&below.stdout).into_owned();
            for id in below.split_whitespace().chain([id]) {
                let _ = Command::new("kill").args(["-9", id]).status();
            }
        }
    }
}

pub fn make_root() -> TempDir {
    tempfile::tempdir().unwrap()
}

pub fn user() -> String {
    run("id", &["-un"]).trim().to_string()
}

/// A path as the server knows it.
pub fn there(path: &Path) -> PathBuf {
    path.to_path_buf()
}

pub fn run(program: &str, args: &[&str]) -> String {
    let output = Command::new(program).args(args).output().unwrap();
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{program} {args:?}: {error}");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn succeeds(program: &str, args: &[&str]) -> bool {
    Command::new(program).args(args).output().is_ok_and(|output| output.status.success())
}

/// The permissions of a file on the server.
pub fn server_mode(path: &Path, expected: u32) -> u32 {
    local_mode(path, expected)
}

/// Tests can make links on the server.
pub const HAS_LINKS: bool = true;

/// The server has pipes and permissions.
pub fn has_linux_server() -> bool {
    true
}

/// The permissions of a file that Ferro created on this computer.
pub fn local_mode(path: &Path, _: u32) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

pub fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// The number of the file on its disk.
pub fn number(path: &Path) -> u64 {
    path.symlink_metadata().unwrap().ino()
}
