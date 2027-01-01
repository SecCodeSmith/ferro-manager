//! The server is the one of MSYS2 with its package `openssh`, or it runs on Linux while this program runs in Wine.
//!
//! In Wine, `tests/linux-server.sh` runs the scripts that are put into the folder
//! `FERRO_TEST_SHELL`. Wine shows the whole file system of Linux as the drive `Z:`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use tempfile::TempDir;

/// The folder for scripts, as Linux knows it.
fn wine_folder() -> Option<String> {
    std::env::var("FERRO_TEST_SHELL").ok()
}

/// The server has pipes and permissions.
pub fn has_linux_server() -> bool {
    wine_folder().is_some()
}

/// Runs a script on the side of the server.
fn shell(script: &str) -> Result<String, String> {
    let Some(folder) = wine_folder() else {
        let msys = std::env::var("FERRO_TEST_MSYS").unwrap_or_else(|_| r"C:\msys64".into());
        let script = format!("PATH=/usr/bin:$PATH; {script}");
        let output =
            Command::new(format!(r"{msys}\usr\bin\bash.exe")).arg("-c").arg(script).output();
        let output = output.expect("these tests need MSYS2 with its package openssh");
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        return if output.status.success() {
            Ok(text(&output.stdout))
        } else {
            Err(text(&output.stderr))
        };
    };
    let job = tempfile::Builder::new().prefix("job-").tempdir_in(format!("Z:{folder}")).unwrap();
    fs::write(job.path().join("new"), script).unwrap();
    fs::rename(job.path().join("new"), job.path().join("script")).unwrap();
    let start = Instant::now();
    loop {
        if let Ok(code) = fs::read_to_string(job.path().join("code")) {
            let output = fs::read(job.path().join("output")).unwrap();
            let output = String::from_utf8_lossy(&output).into_owned();
            return if code.trim() == "0" { Ok(output) } else { Err(output) };
        }
        assert!(start.elapsed() < Duration::from_secs(60), "tests/linux-server.sh does not answer");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

pub struct Sshd(String);

impl Sshd {
    pub fn start(root: &Path) -> Self {
        let root = quote(there(root).to_str().unwrap());
        // OpenSSH refuses private keys that others can read.
        let script = format!(
            "chmod 600 {root}/hosts/*; \
             PATH=$PATH:/usr/sbin; \"$(command -v sshd)\" -D -e -f {root}/config \
             > {root}/log 2>&1 < /dev/null & echo $!"
        );
        Self(shell(&script).unwrap().trim().to_string())
    }

    /// Stops the server and every session.
    pub fn stop(&mut self) {
        let id = std::mem::take(&mut self.0);
        if id.is_empty() {
            return;
        }
        let script = "stop() { for below in $(ps -ef | awk -v id=$1 '$3 == id { print $2 }'); \
                      do stop $below; done; kill -9 $1 2> /dev/null; }; stop";
        let _ = shell(&format!("{script} {id}; true"));
    }
}

pub fn make_root() -> TempDir {
    match wine_folder() {
        Some(folder) => tempfile::tempdir_in(format!("Z:{folder}")).unwrap(),
        None => {
            // The usual path can have a short name such as `RUNNER~1`.
            let folder = std::env::temp_dir().canonicalize().unwrap();
            let folder = folder.to_str().unwrap().trim_start_matches(r"\\?\");
            tempfile::tempdir_in(folder).unwrap()
        }
    }
}

pub fn user() -> String {
    shell("id -un").unwrap().trim().to_string()
}

/// A path as the server knows it.
pub fn there(path: &Path) -> PathBuf {
    let text = path.to_str().unwrap().replace('\\', "/");
    match text.split_once(':') {
        Some((_, rest)) if wine_folder().is_some() => rest.into(),
        Some((drive, rest)) => format!("/{}{rest}", drive.to_lowercase()).into(),
        None => text.into(),
    }
}

fn command(program: &str, args: &[&str]) -> String {
    let words: Vec<_> = [program].iter().chain(args).map(|word| quote(word)).collect();
    words.join(" ")
}

/// Runs a program on the side of the server. Use `text` for paths.
pub fn run(program: &str, args: &[&str]) -> String {
    let script = command(program, args);
    shell(&script).unwrap_or_else(|error| panic!("{script}: {error}"))
}

pub fn succeeds(program: &str, args: &[&str]) -> bool {
    shell(&command(program, args)).is_ok()
}

/// The permissions on the server. MSYS2 shows other ones.
pub fn server_mode(path: &Path, expected: u32) -> u32 {
    if !has_linux_server() {
        return expected;
    }
    let mode = run("stat", &["-c", "%a", there(path).to_str().unwrap()]);
    u32::from_str_radix(mode.trim(), 8).unwrap() & 0o777
}

/// Windows has no such permissions, so there is nothing to compare.
pub fn local_mode(_: &Path, expected: u32) -> u32 {
    expected
}

pub fn set_mode(path: &Path, mode: u32) {
    run("chmod", &[&format!("{mode:o}"), there(path).to_str().unwrap()]);
}

/// The number of the file on its disk.
pub fn number(path: &Path) -> u64 {
    run("stat", &["-c", "%i", there(path).to_str().unwrap()]).trim().parse().unwrap()
}

/// Tests never make links on the server. Wine shows links of Linux as normal folders, and deletes
/// what they lead to.
pub const HAS_LINKS: bool = false;

pub fn symlink(_: impl AsRef<Path>, _: impl AsRef<Path>) -> Result<(), String> {
    Err("there are no links".into())
}
