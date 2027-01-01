use std::fs::{File, Metadata, OpenOptions};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

/// The folder that is always there.
pub const ROOT: &str = "/";

pub const VIEWERS: &[&str] = &["less", "more"];
pub const EDITORS: &[&str] = &["editor", "nano", "vim", "vi"];

/// The folder for the settings of Ferro.
pub fn config_folder() -> PathBuf {
    let folder = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let folder = folder.filter(|path| path.is_absolute());
    folder.unwrap_or_else(|| crate::home().join(".config")).join("ferro")
}

/// Creates or empties a file that only the person can read.
pub fn create_private_file(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)
}

/// Names with a dot are hidden everywhere, and Linux has nothing else.
pub fn is_hidden(_item: &Metadata) -> bool {
    false
}

/// The free bytes of the disk with this folder.
pub fn read_free_space(folder: &Path) -> Option<u64> {
    rustix::fs::statvfs(folder).ok().map(|disk| disk.f_bavail * disk.f_frsize)
}

/// How the shell starts a program, if it is installed.
pub fn find_program(name: &str) -> Option<String> {
    let folders = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&folders)
        .any(|folder| folder.join(name).is_file())
        .then(|| name.to_string())
}

/// The whole path of a folder that was given at the start.
pub fn find_folder(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path).or_else(|_| std::path::absolute(path)).ok()
}
