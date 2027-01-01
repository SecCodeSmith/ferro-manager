//! Test helpers for Linux.

use std::ffi::{OsStr, OsString};
use std::fs::{self, Metadata};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::time::Duration;

use tempfile::TempDir;

pub fn real_path(path: &Path) -> PathBuf {
    path.canonicalize().expect("real path")
}

/// A new folder on another disk.
pub fn other_disk() -> Option<TempDir> {
    let base = std::env::var_os("FERRO_TEST_OTHER_DIR").unwrap_or("/dev/shm".into());
    tempfile::tempdir_in(base).ok()
}

pub fn is_same_disk(a: &Path, b: &Path) -> bool {
    fs::metadata(a).expect("a").dev() == fs::metadata(b).expect("b").dev()
}

/// The number that an item keeps when it is renamed.
pub fn item_number(path: &Path) -> u64 {
    fs::symlink_metadata(path).expect("item").ino()
}

/// Permissions and kind.
pub fn details(meta: &Metadata) -> u32 {
    meta.mode()
}

pub fn set_unusual_details(file: &Path, folder: &Path) {
    let _ = fs::set_permissions(file, PermissionsExt::from_mode(0o750));
    let _ = fs::set_permissions(folder, PermissionsExt::from_mode(0o711));
}

/// Whether this is the stand-in for Windows.
pub fn is_wine() -> bool {
    false
}

/// Whether links can be made here.
pub fn has_links() -> bool {
    true
}

pub fn link_file(target: impl AsRef<Path>, link: impl AsRef<Path>) -> io::Result<()> {
    symlink(target, link)
}

pub fn link_folder(target: impl AsRef<Path>, link: impl AsRef<Path>) -> io::Result<()> {
    symlink(target, link)
}

/// A name that is not valid Unicode.
pub fn odd_name(start: &str, end: &str) -> OsString {
    let mut name = OsString::from(start);
    name.push(OsStr::from_bytes(b"\xff"));
    name.push(end);
    name
}

/// The information file of an item in the trash.
pub fn info_of(stored: &Path) -> PathBuf {
    let mut name = stored.file_name().expect("name").to_os_string();
    name.push(".trashinfo");
    stored.with_file_name("../info").join(name)
}

/// All information files in a home trash.
pub fn infos_in(trash: &Path) -> Vec<PathBuf> {
    super::walk(&trash.join("info"))
}

pub fn is_info(path: &Path) -> bool {
    path.extension() == Some(OsStr::new("trashinfo"))
}

/// Ends this process at once, without any cleaning.
pub fn kill_self() {
    let own = rustix::process::getpid();
    let _ = rustix::process::kill_process(own, rustix::process::Signal::KILL);
    std::thread::sleep(Duration::from_secs(10));
}

pub fn is_killed(status: ExitStatus) -> bool {
    status.signal() == Some(9)
}

pub fn is_private(path: &Path) -> bool {
    let mode = fs::metadata(path).expect("meta").mode() & 0o777;
    mode == if path.is_dir() { 0o700 } else { 0o600 }
}

pub fn is_root() -> bool {
    let root = rustix::process::geteuid().is_root();
    if root {
        eprintln!("skipped: root ignores permissions");
    }
    root
}

/// Takes away the right to read a file. `None` if this person can read everything.
pub fn forbid_reading(file: &Path) -> Option<()> {
    fs::set_permissions(file, PermissionsExt::from_mode(0o0)).expect("mode");
    (!is_root()).then_some(())
}

/// Takes away the right to add items to a folder.
pub fn forbid_adding(folder: &Path) -> Option<()> {
    fs::set_permissions(folder, PermissionsExt::from_mode(0o555)).expect("mode");
    (!is_root()).then_some(())
}
