use std::fs::{DirBuilder, File, OpenOptions};
use std::net::SocketAddr;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use super::{Mount, run};

/// The names of VS Code and its free builds, as they are started.
pub const EDITORS: &[&[&str]] = &[
    &["code"],
    &["codium"],
    &["code-oss"],
    &["code-insiders"],
    &["flatpak", "run", "com.visualstudio.code"],
    &["flatpak", "run", "com.vscodium.codium"],
];

const LIMIT: Duration = Duration::from_secs(30);

/// How a drive was made.
#[derive(Debug, Clone)]
pub enum Way {
    /// GNOME and most other desktops. The address is needed to unmap it.
    Gio(String),
    /// KDE Plasma. It forgets the drive by itself.
    Kio,
}

pub fn make_private_folder(path: &Path) -> std::io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

/// A file that nobody else can open and that is gone when it is closed.
pub fn create_passing_file(folder: &Path) -> std::io::Result<File> {
    let path = folder.join(format!(".ferro-{}", crate::words::make_secret()?));
    let file =
        OpenOptions::new().read(true).write(true).create_new(true).mode(0o600).open(&path)?;
    std::fs::remove_file(&path)?;
    Ok(file)
}

pub fn create_private_file(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)
}

/// Whether the program at the other end belongs to the person who runs Ferro.
pub fn is_from_this_person(peer: SocketAddr, port: u16) -> bool {
    let Ok(me) = std::fs::metadata("/proc/self").map(|me| me.uid()) else { return true };
    match std::fs::read_to_string("/proc/net/tcp") {
        Ok(table) => find_owner(&table, peer.port(), port) == Some(me),
        // Without this table the secret address has to be enough.
        Err(_) => true,
    }
}

/// The user of a connection from the port `from` to the port `to` on this computer.
fn find_owner(table: &str, from: u16, to: u16) -> Option<u32> {
    let end = |port: u16| format!("0100007F:{port:04X}");
    let (from, to) = (end(from), end(to));
    table.lines().find_map(|line| {
        let mut fields = line.split_whitespace().skip(1);
        let is_it = fields.next() == Some(&from) && fields.next() == Some(&to);
        fields.nth(4).filter(|_| is_it)?.parse().ok()
    })
}

pub fn hide_window(_: &mut Command) {}

/// Whether a program is installed.
pub fn has_program(name: &str) -> bool {
    let folders = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&folders).any(|folder| folder.join(name).is_file())
}

/// How the program is started, if it is installed.
pub fn find_editor(words: &[&str]) -> Option<PathBuf> {
    let (program, app) = (words.first()?, words.get(2));
    let is_there = has_program(program)
        && app.is_none_or(|app| {
            let mut command = Command::new(program);
            command.args(["info", app]);
            run(command, Duration::from_secs(5)).is_ok()
        });
    is_there.then(|| program.into())
}

/// Makes a drive of an address. An error is a text for the person.
pub fn mount(port: u16, path: &str, name: &str) -> Result<Mount, String> {
    let mut mount = mount_with_any(port, path)?;
    // The system gives its drives long names.
    if let Ok(link) = make_link(&find_link_folder(), name, &mount.place) {
        mount.place = link;
    }
    Ok(mount)
}

fn find_link_folder() -> PathBuf {
    std::env::home_dir().unwrap_or_default().join("Ferro")
}

/// Makes a short way to a drive, and removes the ones that lead nowhere.
fn make_link(folder: &Path, name: &str, place: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    for entry in std::fs::read_dir(folder)?.flatten() {
        if entry.path().is_symlink() && !entry.path().exists() {
            std::fs::remove_file(entry.path())?;
        }
    }
    let names = (1..100).map(|n| if n == 1 { name.into() } else { format!("{name}-{n}") });
    for link in names.map(|name| folder.join(name)) {
        match std::os::unix::fs::symlink(place, &link) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            result => return result.map(|()| link),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// Takes the short way away, and its folder if it is empty.
fn remove_link(link: &Path) {
    if link.is_symlink() && std::fs::remove_file(link).is_ok() {
        let _ = link.parent().map(std::fs::remove_dir);
    }
}

fn mount_with_any(port: u16, path: &str) -> Result<Mount, String> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let ways = [mount_with_gio as fn(u16, &str) -> _, mount_with_kio];
    let order = if desktop.contains("KDE") { [1, 0] } else { [0, 1] };
    let mut reasons = Vec::new();
    for way in order {
        match ways[way](port, path) {
            Ok(mount) => return Ok(mount),
            Err(reason) => reasons.push(reason),
        }
    }
    Err(format!("{}. {}", reasons.join(". "), "Install gvfs with gvfs-fuse, or kio-fuse."))
}

fn mount_with_gio(port: u16, path: &str) -> Result<Mount, String> {
    let address = format!("dav://127.0.0.1:{port}{path}/");
    let start = |words: &[&str]| {
        let mut command = Command::new("gio");
        command.args(words).arg(&address).env("LC_ALL", "C");
        run(command, LIMIT).map_err(|reason| reason.replace(&address, "the address"))
    };
    start(&["mount"])?;
    let about = start(&["info", "-a", "standard::name"])?;
    let place = about.lines().find_map(|line| line.trim().strip_prefix("local path: "));
    match place.map(PathBuf::from).filter(|place| place.is_dir()) {
        Some(place) => Ok(Mount { place, way: Way::Gio(address) }),
        None => {
            let _ = start(&["mount", "-u"]);
            Err("gio made a drive that has no folder".into())
        }
    }
}

fn mount_with_kio(port: u16, path: &str) -> Result<Mount, String> {
    let mut command = Command::new("busctl");
    let service = ["org.kde.KIOFuse", "/org/kde/KIOFuse", "org.kde.KIOFuse.VFS"];
    command.args(["--user", "call"]).args(service).args(["mountUrl", "s"]);
    command.arg(format!("webdav://127.0.0.1:{port}{path}/"));
    let answer = run(command, LIMIT).map_err(|_| "kio-fuse did not answer".to_string())?;
    let place = answer.strip_prefix("s \"").and_then(|rest| rest.strip_suffix('"'));
    match place.map(PathBuf::from).filter(|place| place.is_dir()) {
        Some(place) => Ok(Mount { place, way: Way::Kio }),
        None => Err("kio-fuse made no drive".into()),
    }
}

pub fn unmount(mount: &Mount) -> Result<(), String> {
    remove_link(&mount.place);
    match &mount.way {
        Way::Gio(address) => {
            let mut command = Command::new("gio");
            command.args(["mount", "-u", address]);
            run(command, Duration::from_secs(10)).map(drop)
        }
        Way::Kio => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn links() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, drive) = (dir.path().join("Ferro"), dir.path().join("drive"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir(&drive).unwrap();
        std::fs::write(folder.join("web"), "mine").unwrap();
        std::os::unix::fs::symlink("/gone", folder.join("old")).unwrap();
        let link = make_link(&folder, "web", &drive).unwrap();
        assert_eq!(link, folder.join("web-2"));
        assert!(link.is_dir() && !folder.join("old").is_symlink());
        remove_link(&link);
        remove_link(&folder.join("web"));
        assert!(drive.is_dir() && !link.is_symlink() && folder.join("web").is_file());
    }

    /// Scenario: Another person on the same computer
    #[test]
    fn owners() {
        let table = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid\n   \
            0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 1\n   \
            1: 0100007F:C350 0100007F:1F90 01 00000000:00000000 00:00000000 00000000  1001        0 2\n";
        assert_eq!(find_owner(table, 50000, 8080), Some(1001));
        assert_eq!(find_owner(table, 50001, 8080), None);
    }
}
