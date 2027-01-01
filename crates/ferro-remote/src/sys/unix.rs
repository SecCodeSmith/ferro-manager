//! Linux and other systems like it.

use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::fs::{DirBuilder, File, Metadata, OpenOptions, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use ferro_core::Reason;
use rustix::fs::{AtFlags, CWD, OFlags, RenameFlags};
use rustix::io::Errno;
use ssh2::{FileStat, Session, Sftp};

// Files on this computer.

pub(crate) fn reason_from_io(error: io::Error) -> Reason {
    match error.raw_os_error() {
        Some(code) => Errno::from_raw_os_error(code).into(),
        None => Reason::System(error.to_string()),
    }
}

/// The path in the form that the system needs.
pub(crate) fn exact_path(path: &Path) -> Cow<'_, Path> {
    Cow::Borrowed(path)
}

/// Whether an item can have this path.
pub(crate) fn check_target(_: &Path) -> Result<(), Reason> {
    Ok(())
}

/// The path as the disk has it, if two different paths can lead to the same file.
pub(crate) fn find_stored_path(_: &Path) -> Option<PathBuf> {
    None
}

/// The same text for all names that mean the same file.
pub(crate) fn fold_name(name: &str) -> String {
    name.to_string()
}

pub(crate) fn read_mode(meta: &Metadata) -> u32 {
    meta.mode() & 0o777
}

pub(crate) fn set_mode(file: &File, mode: u32) -> io::Result<()> {
    file.set_permissions(Permissions::from_mode(mode))
}

/// Other users can read the file.
pub(crate) fn is_exposed(meta: &Metadata) -> bool {
    meta.permissions().mode() & 0o077 != 0
}

pub(crate) fn make_folder_builder(mode: u32) -> DirBuilder {
    let mut builder = DirBuilder::new();
    builder.mode(mode);
    builder
}

/// Files that are created with these options get this mode.
pub(crate) fn make_file_options(mode: u32) -> OpenOptions {
    let mut options = OpenOptions::new();
    options.mode(mode);
    options
}

/// Opens an item that was a file. A link or pipe that took its place is not opened.
pub(crate) fn open_file(path: &Path) -> io::Result<File> {
    let flags = (OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32;
    OpenOptions::new().read(true).custom_flags(flags).open(path)
}

pub(crate) fn remove_file(path: &Path) -> io::Result<()> {
    std::fs::remove_file(path)
}

pub(crate) fn flush_folder(path: &Path) -> io::Result<()> {
    File::open(path).and_then(|folder| folder.sync_all())
}

pub(crate) fn rename_without_replacing(part: &Path, target: &Path) -> Result<(), Reason> {
    match rustix::fs::renameat_with(CWD, part, CWD, target, RenameFlags::NOREPLACE) {
        // Some file systems do not know this flag, but have hard links.
        Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {
            rustix::fs::linkat(CWD, part, CWD, target, AtFlags::empty())
                .and_then(|()| rustix::fs::unlink(part))
                .map_err(|errno| match errno {
                    Errno::PERM | Errno::OPNOTSUPP | Errno::MLINK => {
                        Reason::System("this file system cannot rename safely".into())
                    }
                    other => other.into(),
                })
        }
        other => other.map_err(Into::into),
    }
}

/// Renames a file over another one in one step.
pub(crate) fn rename_and_replace(part: &Path, target: &Path) -> io::Result<()> {
    std::fs::rename(part, target)
}

/// The file behind a link.
pub(crate) fn follow_link(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Values that change when a file is written or replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Version {
    number: u64,
    pub size: u64,
    time: (i64, i64),
}

pub(crate) fn read_version(path: &Path) -> io::Result<Version> {
    let meta = path.metadata()?;
    let time = (meta.mtime(), meta.mtime_nsec());
    Ok(Version { number: meta.ino(), size: meta.len(), time })
}

/// Another program keeps the file for itself.
pub(crate) fn is_in_use(_: &io::Error) -> bool {
    false
}

// SSH.

/// The host keys that are valid for every user of this computer.
pub(crate) fn find_system_hosts() -> PathBuf {
    "/etc/ssh/ssh_known_hosts".into()
}

pub(crate) fn login_with_key(
    session: &Session,
    user: &str,
    key: &Path,
    secret: Option<&str>,
) -> Result<(), ssh2::Error> {
    session.userauth_pubkey_file(user, None, key, secret)
}

// Paths on a server.

/// The path as the server knows it.
pub(crate) fn to_server(path: &Path) -> Result<Cow<'_, Path>, Reason> {
    Ok(Cow::Borrowed(path))
}

/// A whole path that the server sent or a person wrote.
pub(crate) fn from_server(path: PathBuf) -> PathBuf {
    path
}

/// A path of a server with its normal separators.
pub(crate) fn tidy_server_path(path: PathBuf) -> PathBuf {
    path
}

/// A name that a person chose for an item on a server.
pub(crate) fn make_server_name(name: &OsStr) -> Result<OsString, ferro_core::Error> {
    ferro_core::check_name(name)?;
    Ok(name.to_os_string())
}

/// The paths of the items in a folder, as far as the server is honest, and their attributes.
pub(crate) fn read_server_folder(
    sftp: &Sftp,
    folder: &Path,
) -> Result<Vec<(PathBuf, FileStat)>, ssh2::Error> {
    sftp.readdir(folder)
}

pub(crate) fn read_server_link(sftp: &Sftp, path: &Path) -> PathBuf {
    sftp.readlink(path).unwrap_or_default()
}

/// The real path of an item, without links.
pub(crate) fn find_real_path(sftp: &Sftp, path: &Path) -> Result<PathBuf, ssh2::Error> {
    sftp.realpath(path)
}
