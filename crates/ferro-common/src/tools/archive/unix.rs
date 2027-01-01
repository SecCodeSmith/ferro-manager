//! Programs that unpack, and rights of files.

use std::fs::{File, Metadata, Permissions};
use std::io::{Read, Seek};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::Path;
use std::process::{Command, Stdio};

use super::Kind;
use crate::sys::locate_program;

pub const HINT: &str = "It may be damaged.";

/// A program and its words. The last word is the link to the archive, if it needs one.
type Known = (&'static str, &'static [&'static str]);

/// The password is surely wrong. Without one the programs would ask for it on the terminal.
const BSDTAR: Known = (
    "bsdtar",
    &["-x", "-f", "-", "--no-same-owner", "--no-same-permissions", "--passphrase", "none"],
);
const SEVEN_ZIP: &[&str] = &["x", "-y", "-pnone", "-bd", "-bso0", "../../source"];

/// `unzip` tells about a missing password only without `-q`.
const ZIP: &[Known] =
    &[BSDTAR, ("unzip", &["-o", "-Pnone", "../../source"]), ("7zz", SEVEN_ZIP), ("7z", SEVEN_ZIP)];
const SEVEN: &[Known] = &[("7zz", SEVEN_ZIP), ("7z", SEVEN_ZIP), BSDTAR];
/// Some packages of `7z` come without RAR, and `unrar` wants an ending.
const RAR: &[Known] = &[
    ("unrar", &["x", "-y", "-o+", "-p-", "-idn", "../../source.rar"]),
    ("7zz", SEVEN_ZIP),
    BSDTAR,
    ("7z", SEVEN_ZIP),
];

pub struct Tool {
    pub command: Command,
    /// The program says 1 if something small was wrong.
    pub warns_with_one: bool,
    /// The path of the link to the archive, seen from the folder of the program.
    source: Option<&'static str>,
}

/// The first program that is installed, or what to install.
pub fn choose_tool(kind: Kind, archive: &Path) -> Result<Tool, String> {
    match kind {
        Kind::Tar => prepare_tar(archive),
        Kind::Zip => prepare_first(ZIP, "unzip", archive),
        Kind::SevenZip => prepare_first(SEVEN, "7zip", archive),
        Kind::Rar => prepare_first(RAR, "unrar", archive),
    }
}

pub fn prepare_first(known: &[Known], needed: &str, archive: &Path) -> Result<Tool, String> {
    let found = known.iter().find_map(|(name, words)| Some((locate_program(name)?, *words)));
    let (program, words) = found.ok_or_else(|| ask_to_install(needed))?;
    let source = words.last().copied().filter(|word| word.starts_with("../"));
    let mut command = prepare(&program);
    command.args(words);
    if source.is_none() {
        command.stdin(open(archive)?);
    }
    Ok(Tool { command, warns_with_one: source.is_some(), source })
}

fn ask_to_install(program: &str) -> String {
    format!("Install {program} to open this archive.")
}

fn open(archive: &Path) -> Result<File, String> {
    File::open(archive).map_err(|e| format!("The archive cannot be opened: {e}"))
}

fn prepare_tar(archive: &Path) -> Result<Tool, String> {
    let mut file = open(archive)?;
    let mut start = Vec::new();
    let read = file.by_ref().take(6).read_to_end(&mut start).and_then(|_| file.rewind());
    read.map_err(|e| format!("The archive cannot be read: {e}"))?;
    let unpacker = match start.as_slice() {
        [0x1f, 0x8b, ..] => Some(("-z", "gzip")),
        [b'B', b'Z', b'h', ..] => Some(("-j", "bzip2")),
        [0xfd, b'7', b'z', b'X', b'Z', 0] => Some(("-J", "xz")),
        [0x28, 0xb5, 0x2f, 0xfd, ..] => Some(("--zstd", "zstd")),
        _ => None,
    };
    let program = locate_program("tar").ok_or_else(|| ask_to_install("tar"))?;
    let mut command = prepare(&program);
    command.args(["-x", "-f", "-", "--no-same-owner", "--no-same-permissions"]).stdin(file);
    if let Some((word, needed)) = unpacker {
        locate_program(needed).ok_or_else(|| ask_to_install(needed))?;
        command.arg(word);
    }
    Ok(Tool { command, warns_with_one: false, source: None })
}

fn prepare(program: &Path) -> Command {
    let mut command = Command::new(program);
    // These can hold options that allow more.
    for name in ["TAR_OPTIONS", "UNZIP", "UNZIPOPT", "LANGUAGE"] {
        command.env_remove(name);
    }
    // Names stay as they are, and the messages are in English.
    command.env("LC_ALL", "C.UTF-8").stdin(Stdio::null());
    command
}

/// Gives the archive a name that means nothing to the program. Some read `*` and `[` in it.
pub fn place_source(tool: &Tool, archive: &Path, root: &Path) -> std::io::Result<()> {
    match tool.source {
        Some(source) => std::os::unix::fs::symlink(archive, root.join(source)),
        None => Ok(()),
    }
}

/// Creates a folder that only the person can open, if it is not there.
pub fn create_private_folder(path: &Path) -> std::io::Result<()> {
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(path)
}

/// Lets the person open an item and takes special rights away. `meta` is not the one of the target
/// of a link.
pub fn tidy_item(path: &Path, meta: &Metadata) {
    let needed = match meta {
        meta if meta.is_symlink() => return,
        meta if meta.is_dir() => 0o700,
        meta if meta.is_file() => 0o400,
        _ => {
            let _ = std::fs::remove_file(path);
            return;
        }
    };
    let mode = meta.permissions().mode() & 0o7777;
    let wanted = mode & 0o777 | needed;
    if mode != wanted {
        let _ = std::fs::set_permissions(path, Permissions::from_mode(wanted));
    }
}
