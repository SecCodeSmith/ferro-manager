use std::fs::{File, Metadata};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

use winsafe::{GetDiskFreeSpaceEx, HKEY, RegistryValue, co};

/// The folder that is always there.
pub const ROOT: &str = "C:\\";

/// `more` of Windows cannot go back and does not know UTF-8.
pub const VIEWERS: &[&str] = &["less", "notepad"];
/// `edit` is part of new versions of Windows 11 and works in the terminal.
pub const EDITORS: &[&str] = &["edit", "notepad"];

/// The folder for the settings of Ferro.
pub fn config_folder() -> PathBuf {
    let folder = std::env::var_os("APPDATA").map(PathBuf::from);
    let folder = folder.filter(|path| path.is_absolute());
    folder.unwrap_or_else(|| crate::home().join("AppData\\Roaming")).join("Ferro")
}

/// Creates or empties a file. Windows already keeps the folders of a person private.
pub fn create_private_file(path: &Path) -> std::io::Result<File> {
    File::create(path)
}

/// Whether the person chose dark apps in the settings of Windows.
pub fn read_system_dark() -> Option<bool> {
    let folder = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
    let value = HKEY::CURRENT_USER.RegGetValue(
        Some(folder),
        Some("AppsUseLightTheme"),
        co::RRF::RT_REG_DWORD,
    );
    match value.ok()? {
        RegistryValue::Dword(light) => Some(light == 0),
        _ => None,
    }
}

pub fn is_hidden(item: &Metadata) -> bool {
    item.file_attributes() & co::FILE_ATTRIBUTE::HIDDEN.raw() != 0
}

/// Windows tells this only about open files.
pub fn read_hard_link(_item: &Metadata) -> Option<(u64, u64)> {
    None
}

/// Every folder is on a disk.
pub fn read_system_folders() -> Vec<PathBuf> {
    Vec::new()
}

/// The free bytes of the disk with this folder.
pub fn read_free_space(folder: &Path) -> Option<u64> {
    // A share needs the last `\`.
    let folder = folder.join("");
    let mut free = 0;
    GetDiskFreeSpaceEx(Some(folder.to_str()?), Some(&mut free), None, None).ok()?;
    Some(free)
}

/// Creates a symbolic link. An item with this name is never replaced.
pub fn create_link(target: &Path, link: &Path, is_folder: bool) -> std::io::Result<()> {
    use std::os::windows::fs::{symlink_dir, symlink_file};
    // The person has no right to create links.
    const NOT_HELD: i32 = 1314;
    let result = if is_folder { symlink_dir(target, link) } else { symlink_file(target, link) };
    result.map_err(|e| match e.raw_os_error() {
        Some(NOT_HELD) => std::io::Error::other(
            "Windows lets only administrators create links, or everyone in its developer mode",
        ),
        _ => e,
    })
}

/// A program of Windows itself. The whole path makes sure that no file in the shown folder is
/// started instead.
pub fn system_program(name: &str) -> PathBuf {
    system_folder().join(name)
}

fn system_folder() -> PathBuf {
    let windows = std::env::var_os("SystemRoot").map(PathBuf::from);
    let windows = windows.filter(|path| path.is_absolute());
    windows.unwrap_or_else(|| "C:\\Windows".into()).join("System32")
}

/// How the shell starts a program, if it is installed.
pub fn find_program(name: &str) -> Option<String> {
    let folders = std::env::var_os("PATH").unwrap_or_default();
    let folders = std::iter::once(system_folder()).chain(std::env::split_paths(&folders));
    let mut programs = folders.filter(|folder| folder.is_absolute()).map(|folder| {
        let program = folder.join(format!("{name}.exe"));
        program.is_file().then_some(program)
    });
    let program = programs.find_map(|program| program)?;
    Some(crate::shell::quote_word(program.to_str()?))
}

/// How a command names this file, if it is a program.
pub fn read_program_name(path: &Path) -> Option<String> {
    let kind = path.extension()?;
    let is_program = ["exe", "com", "bat", "cmd"].iter().any(|one| kind.eq_ignore_ascii_case(one));
    is_program.then(|| path.file_stem()?.to_str().map(String::from)).flatten()
}

/// The whole path of a folder that was given at the start. Like in the Explorer, links stay links.
pub fn find_folder(path: &Path) -> Option<PathBuf> {
    std::path::absolute(path).ok()
}
