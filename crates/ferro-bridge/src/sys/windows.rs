use std::fs::{File, OpenOptions};
use std::net::SocketAddr;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use super::{Mount, run};

pub const EDITORS: &[&[&str]] = &[&["code.cmd"], &["codium.cmd"], &["code-insiders.cmd"]];

const LIMIT: Duration = Duration::from_secs(45);
/// `FILE_FLAG_DELETE_ON_CLOSE`.
const GONE_WHEN_CLOSED: u32 = 0x0400_0000;
/// `CREATE_NO_WINDOW`.
const NO_WINDOW: u32 = 0x0800_0000;

/// Windows has one way, and the drive knows its letter.
#[derive(Debug, Clone)]
pub struct Way;

/// The folder is in the profile of the person, which others cannot read.
pub fn make_private_folder(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)
}

/// A file that is gone when it is closed.
pub fn create_passing_file(folder: &Path) -> std::io::Result<File> {
    let path = folder.join(format!(".ferro-{}", crate::words::make_secret()?));
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true).custom_flags(GONE_WHEN_CLOSED).open(path)
}

pub fn create_private_file(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

/// Windows tells this only to programs with more rights. The secret address has to be enough.
pub fn is_from_this_person(_: SocketAddr, _: u16) -> bool {
    true
}

pub fn hide_window(command: &mut Command) {
    command.creation_flags(NO_WINDOW);
}

/// Where the program is, also if it is not in `PATH`.
pub fn find_editor(words: &[&str]) -> Option<PathBuf> {
    let name = words.first()?;
    let path = std::env::var_os("PATH").unwrap_or_default();
    let known = ["LOCALAPPDATA", "ProgramFiles"].iter().filter_map(|variable| {
        let folder = PathBuf::from(std::env::var_os(variable)?);
        let programs = if *variable == "LOCALAPPDATA" { folder.join("Programs") } else { folder };
        Some(programs.join(r"Microsoft VS Code\bin"))
    });
    let mut folders = std::env::split_paths(&path).chain(known);
    folders.find_map(|folder| Some(folder.join(name)).filter(|program| program.is_file()))
}

/// Makes a drive of an address. Windows chooses a free letter.
pub fn mount(port: u16, path: &str, _: &str) -> Result<Mount, String> {
    let address = format!("http://127.0.0.1:{port}{path}");
    let mut command = Command::new("net");
    command.args(["use", "*", &address, "/persistent:no"]);
    let said = run(command, LIMIT).map_err(|reason| {
        let reason = reason.replace(&address, "the address");
        format!("{reason}. Windows needs its service WebClient for this.")
    })?;
    match find_letter(&said) {
        Some(letter) => Ok(Mount { place: format!("{letter}\\").into(), way: Way }),
        None => Err("Windows did not tell the letter of the new drive.".into()),
    }
}

/// The words of Windows depend on the language, but not the letter.
fn find_letter(said: &str) -> Option<&str> {
    said.split(|c: char| c.is_whitespace() || "\"'.,".contains(c))
        .find(|word| matches!(word.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic()))
}

pub fn unmount(mount: &Mount) -> Result<(), String> {
    let Mount { place, way: Way } = mount;
    let mut command = Command::new("net");
    let letter = place.to_string_lossy();
    command.args(["use", letter.trim_end_matches('\\'), "/delete", "/y"]);
    run(command, Duration::from_secs(10)).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters() {
        for said in ["Drive Z: is now connected to \\\\127.0.0.1@80\\x.", "Laufwerk Z: ist jetzt"] {
            assert_eq!(find_letter(said), Some("Z:"));
        }
        assert_eq!(find_letter("The command completed."), None);
    }
}
