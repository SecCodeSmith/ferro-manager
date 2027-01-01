//! `tar.exe` of Windows reads every type that Windows itself can open.

use std::fs::{File, Metadata};
use std::path::Path;
use std::process::Command;

use super::Kind;
use crate::sys::system_program;

pub const HINT: &str = "It may be damaged, or a newer Windows is needed for it.";

pub struct Tool {
    pub command: Command,
    /// 1 is an error here.
    pub warns_with_one: bool,
}

pub fn choose_tool(_: Kind, archive: &Path) -> Result<Tool, String> {
    let program = system_program("tar.exe");
    if !program.is_file() {
        return Err("This Windows has no tar.exe. Install the updates of Windows first.".into());
    }
    let file = File::open(archive).map_err(|e| format!("The archive cannot be opened: {e}"))?;
    let mut command = Command::new(program);
    // The password is surely wrong. Without one the program would ask for it.
    command.args(["-x", "-f", "-", "--no-same-owner", "--no-same-permissions"]);
    command.args(["--passphrase", "none"]).stdin(file);
    Ok(Tool { command, warns_with_one: false })
}

/// The program reads the archive as its input.
pub fn place_source(_: &Tool, _: &Path, _: &Path) -> std::io::Result<()> {
    Ok(())
}

/// Windows already keeps the folders of a person private.
pub fn create_private_folder(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)
}

/// Removes links with a whole path. Even a look at one can send the login to another computer.
pub fn tidy_item(path: &Path, meta: &Metadata) {
    let leads_away = || std::fs::read_link(path).map_or(true, |target| target.has_root());
    if meta.is_symlink() && leads_away() && std::fs::remove_file(path).is_err() {
        // A link to a folder is removed like a folder.
        let _ = std::fs::remove_dir(path);
    }
}
