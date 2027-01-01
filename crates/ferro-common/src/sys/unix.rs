use std::fs::{File, Metadata, OpenOptions};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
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

/// What a file with several names has in common with its other names.
pub fn read_hard_link(item: &Metadata) -> Option<(u64, u64)> {
    (item.nlink() > 1).then(|| (item.dev(), item.ino()))
}

/// Folders that are not on a disk, such as `/proc`. They can claim any size.
pub fn read_system_folders() -> Vec<PathBuf> {
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    let folder = |line: &str| {
        let mut words = line.split(' ').skip(1);
        let folder = words.next()?;
        matches!(words.next()?, "proc" | "sysfs").then(|| folder.into())
    };
    mounts.lines().filter_map(folder).collect()
}

/// The free bytes of the disk with this folder.
pub fn read_free_space(folder: &Path) -> Option<u64> {
    rustix::fs::statvfs(folder).ok().map(|disk| disk.f_bavail * disk.f_frsize)
}

/// Creates a symbolic link. An item with this name is never replaced.
pub fn create_link(target: &Path, link: &Path, _is_folder: bool) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

/// The whole path of a program, if it is installed.
pub fn locate_program(name: &str) -> Option<PathBuf> {
    let folders = std::env::var_os("PATH").unwrap_or_default();
    let folders = std::env::split_paths(&folders).filter(|folder| folder.is_absolute());
    folders.map(|folder| folder.join(name)).find(|program| program.is_file())
}

/// How the shell starts a program, if it is installed.
pub fn find_program(name: &str) -> Option<String> {
    let folders = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&folders)
        .any(|folder| folder.join(name).is_file())
        .then(|| name.to_string())
}

/// How a command names this file, if it is a program.
pub fn read_program_name(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let is_program = meta.is_file() && meta.permissions().mode() & 0o111 != 0;
    is_program.then(|| path.file_name()?.to_str().map(String::from)).flatten()
}

/// The whole path of a folder that was given at the start.
pub fn find_folder(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path).or_else(|_| std::path::absolute(path)).ok()
}
/// Whether the desktop is dark. This asks the same service as browsers do, and can take a moment.
/// Over SSH it would be the desktop of the wrong computer.
pub fn read_system_dark() -> Option<bool> {
    if std::env::var_os("SSH_CONNECTION").is_some() {
        return None;
    }
    let (service, path) = ("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop");
    let settings = "org.freedesktop.portal.Settings";
    let question = ["org.freedesktop.appearance", "color-scheme"];
    let run = |program: &str, arguments: &[&str]| {
        let mut command = std::process::Command::new(program);
        let output = command.args(arguments).args(question).stdin(std::process::Stdio::null());
        let output = output.output().ok().filter(|output| output.status.success())?;
        read_scheme(&String::from_utf8_lossy(&output.stdout))
    };
    let read = format!("{settings}.Read");
    run("busctl", &["--user", "--timeout=5", "call", service, path, settings, "Read", "ss"])
        .or_else(|| {
            let place = ["--dest", service, "--object-path", path, "--method", &read];
            run("gdbus", &[&["call", "--session", "--timeout=5"][..], &place].concat())
        })
}

/// `v v u 1` or `(<<uint32 1>>,)`: 1 is dark and 2 is light. With 0 the person chose nothing.
fn read_scheme(answer: &str) -> Option<bool> {
    let mut numbers = answer.split(|c: char| !c.is_ascii_digit()).filter(|part| !part.is_empty());
    match numbers.next_back()? {
        "1" => Some(true),
        "2" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Scenario: The system is dark
    #[test]
    fn schemes() {
        assert_eq!(read_scheme("v v u 1\n"), Some(true));
        assert_eq!(read_scheme("(<<uint32 2>>,)\n"), Some(false));
        assert_eq!(read_scheme("(<uint32 0>,)"), None);
        assert_eq!(read_scheme(""), None);
    }
}
