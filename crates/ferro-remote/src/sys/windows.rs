//! Windows.

use std::borrow::Cow;
use std::cell::Cell;
use std::ffi::{OsStr, OsString};
use std::fs::{DirBuilder, File, Metadata, OpenOptions};
use std::io;
use std::os::windows::fs::{FileTypeExt, OpenOptionsExt};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Once;
use std::time::Duration;

use ferro_core::Reason;
use ssh2::{ErrorCode, FileStat, Session, Sftp};
use winsafe::co::MOVEFILE;

use super::windows_names::{UNUSABLE, find_problem, restore_path, store_name, store_path};

// Files on this computer.

const SHARING_VIOLATION: i32 = 32;
const LOCK_VIOLATION: i32 = 33;

pub(crate) fn reason_from_io(error: io::Error) -> Reason {
    match error.raw_os_error() {
        Some(2 | 3) => Reason::NotFound,
        Some(5 | 19) => Reason::Permission,
        Some(17) => Reason::OtherDisk,
        Some(SHARING_VIOLATION | LOCK_VIOLATION) => {
            Reason::System("another program is using this file".into())
        }
        Some(39 | 112) => Reason::Full,
        Some(80 | 183) => Reason::Exists,
        Some(145) => Reason::NotEmpty,
        _ => Reason::System(error.to_string()),
    }
}

/// The path in the form that the system uses as it is. Otherwise `end.` would be read as `end`,
/// and long paths would not work.
pub(crate) fn exact_path(path: &Path) -> Cow<'_, Path> {
    let has_parts = |path: &Path| path.components().any(|part| part == Component::ParentDir);
    let full = match path.is_absolute() && !has_parts(path) {
        true => path.to_path_buf(),
        false => match std::path::absolute(path) {
            Ok(full) => full,
            Err(_) => return Cow::Borrowed(path),
        },
    };
    let mut parts = full.components();
    let mut exact = match parts.next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(letter) => OsString::from(format!(r"\\?\{}:", char::from(letter))),
            Prefix::UNC(server, share) => {
                let mut start = OsString::from(r"\\?\UNC\");
                start.push(server);
                start.push(r"\");
                start.push(share);
                start
            }
            _ => return Cow::Owned(full),
        },
        _ => return Cow::Borrowed(path),
    };
    let mut is_empty = true;
    for part in parts {
        if let Component::Normal(name) = part {
            exact.push(r"\");
            exact.push(name);
            is_empty = false;
        }
    }
    if is_empty {
        exact.push(r"\");
    }
    Cow::Owned(exact.into())
}

/// Whether an item can have this path. Otherwise a name from a server could lead to another
/// folder, a device or a hidden part of another file.
pub(crate) fn check_target(path: &Path) -> Result<(), Reason> {
    let name = path.file_name().unwrap_or_default();
    let refuse = |name: &str, why: &str| {
        Err(Reason::System(format!("“{name}” cannot be a name on Windows: {why}")))
    };
    let Some(text) = name.to_str() else {
        return refuse(&name.to_string_lossy(), "it is not valid text");
    };
    if text.contains(UNUSABLE) {
        return Err(explain_unusable(text));
    }
    let text = restore_path(text);
    if let Some(why) = find_problem(&text) {
        return refuse(&text, why);
    }
    // `PROGRA~1` can be a second name of `Program Files`.
    if text.contains('~')
        && let Some(stored) = find_stored_path(path)
        && !stored
            .file_name()
            .is_some_and(|stored| fold_name(&stored.to_string_lossy()) == fold_name(&text))
    {
        return refuse(&text, "it is the short name of another item");
    }
    Ok(())
}

/// The path as the disk has it, if two different paths can lead to the same file.
pub(crate) fn find_stored_path(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(exact_path(path)).ok()
}

/// The same text for all names that mean the same file.
pub(crate) fn fold_name(name: &str) -> String {
    name.to_lowercase()
}

/// Windows has no such permissions. A server gets the usual ones.
pub(crate) fn read_mode(meta: &Metadata) -> u32 {
    if meta.is_dir() { 0o755 } else { 0o644 }
}

pub(crate) fn set_mode(_: &File, _: u32) -> io::Result<()> {
    Ok(())
}

/// Files get the permissions of their folder. Windows keeps the profile folder private.
pub(crate) fn is_exposed(_: &Metadata) -> bool {
    false
}

pub(crate) fn make_folder_builder(_: u32) -> DirBuilder {
    DirBuilder::new()
}

pub(crate) fn make_file_options(_: u32) -> OpenOptions {
    OpenOptions::new()
}

/// Opens an item that was a file. A link that took its place is not read.
pub(crate) fn open_file(path: &Path) -> io::Result<File> {
    let file = File::open(path)?;
    match path.symlink_metadata()?.is_file() {
        true => Ok(file),
        false => Err(io::Error::other("the file was replaced by something else")),
    }
}

/// Virus scanners and indexers open new files for a moment.
fn wait_while_in_use(mut step: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    for _ in 0..10 {
        match step() {
            Err(e) if e.raw_os_error() == Some(SHARING_VIOLATION) => {
                std::thread::sleep(Duration::from_millis(30));
            }
            other => return other,
        }
    }
    step()
}

/// Removes a file or a link, but never what a link leads to.
pub(crate) fn remove_file(path: &Path) -> io::Result<()> {
    let meta = path.symlink_metadata()?;
    if meta.file_type().is_symlink_dir() {
        return std::fs::remove_dir(path);
    }
    let result = wait_while_in_use(|| std::fs::remove_file(path));
    let mut permissions = meta.permissions();
    match result {
        // The read-only mark protects the content. On Linux such a file can be removed as well.
        Err(e)
            if e.kind() == io::ErrorKind::PermissionDenied
                && permissions.readonly()
                && meta.is_file() =>
        {
            let before = permissions.clone();
            #[allow(clippy::permissions_set_readonly_false)] // Only the mark of Windows is meant.
            permissions.set_readonly(false);
            std::fs::set_permissions(path, permissions)?;
            std::fs::remove_file(path).inspect_err(|_| {
                let _ = std::fs::set_permissions(path, before);
            })
        }
        other => other,
    }
}

/// Windows cannot flush a folder. Renames wait until they are stored.
pub(crate) fn flush_folder(_: &Path) -> io::Result<()> {
    Ok(())
}

pub(crate) fn rename_without_replacing(part: &Path, target: &Path) -> Result<(), Reason> {
    let text = |path: &Path| match exact_path(path).to_str() {
        Some(text) => Ok(text.to_string()),
        None => Err(io::Error::other("the name is not valid text")),
    };
    let rename = |from: String, to: String| {
        wait_while_in_use(|| {
            winsafe::MoveFileEx(&from, Some(&to), MOVEFILE::WRITE_THROUGH)
                .map_err(|e| io::Error::from_raw_os_error(e.raw() as i32))
        })
    };
    text(part).and_then(|part| rename(part, text(target)?)).map_err(reason_from_io)
}

/// Renames a file over another one in one step.
pub(crate) fn rename_and_replace(part: &Path, target: &Path) -> io::Result<()> {
    let (part, target) = (exact_path(part), exact_path(target));
    wait_while_in_use(|| std::fs::rename(&part, &target))?;
    // This stores the new name as well. The file is complete in any case.
    let _ = OpenOptions::new().write(true).open(&target).and_then(|file| file.sync_all());
    Ok(())
}

/// The file behind a link.
pub(crate) fn follow_link(path: &Path) -> PathBuf {
    match path.is_symlink() {
        true => std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()),
        false => path.to_path_buf(),
    }
}

/// Values that change when a file is written or replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Version {
    number: u64,
    pub size: u64,
    time: Option<u64>,
}

pub(crate) fn read_version(path: &Path) -> io::Result<Version> {
    // Without the right to read or write, this works even while an editor locks the file.
    let file = OpenOptions::new().access_mode(0).open(path)?;
    let info = winapi_util::file::information(&file)?;
    Ok(Version { number: info.file_index(), size: info.file_size(), time: info.last_write_time() })
}

/// Another program keeps the file for itself.
pub(crate) fn is_in_use(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(SHARING_VIOLATION | LOCK_VIOLATION))
}

// SSH.

/// The host keys that are valid for every user of this computer.
pub(crate) fn find_system_hosts() -> PathBuf {
    let data = std::env::var_os("ProgramData").unwrap_or_else(|| r"C:\ProgramData".into());
    PathBuf::from(data).join(r"ssh\ssh_known_hosts")
}

/// Ferro reads the file itself, because libssh2 does not find it if its path has letters that the
/// old character set of this computer lacks.
pub(crate) fn login_with_key(
    session: &Session,
    user: &str,
    key: &Path,
    secret: Option<&str>,
) -> Result<(), ssh2::Error> {
    let fail = |text| ssh2::Error::new(ErrorCode::Session(-16), text);
    let text = std::fs::read(key).map(zeroize::Zeroizing::new);
    let text = text.map_err(|_| fail("the key file cannot be read"))?;
    let text = std::str::from_utf8(&text).map_err(|_| fail("the key file is not valid text"))?;
    let text = zeroize::Zeroizing::new(text.replace("\r\n", "\n"));
    session.userauth_pubkey_memory(user, None, &text, secret)
}

// Paths on a server.

fn explain_unusable(name: &str) -> Reason {
    let name = restore_path(name).replace(UNUSABLE, "\\");
    Reason::System(format!(
        "“{name}” cannot be used from Windows: its name has a \\ or is not text"
    ))
}

/// The path as the server knows it.
pub(crate) fn to_server(path: &Path) -> Result<Cow<'_, Path>, Reason> {
    match path.to_str() {
        Some(text) if !text.contains(UNUSABLE) => Ok(Cow::Owned(restore_path(text).into())),
        _ => Err(explain_unusable(&path.file_name().unwrap_or_default().to_string_lossy())),
    }
}

/// A whole path that the server sent or a person wrote.
pub(crate) fn from_server(path: PathBuf) -> PathBuf {
    store_path(&path.to_string_lossy()).into()
}

/// A name as `read_server_folder` returns it.
#[cfg(test)]
pub(crate) fn store_sent_name(name: &str) -> OsString {
    store_name(name).into()
}

/// A path of a server with its normal separators.
pub(crate) fn tidy_server_path(path: PathBuf) -> PathBuf {
    match path.to_str() {
        Some(text) if text.contains('\\') => text.replace('\\', "/").into(),
        _ => path,
    }
}

/// A name that a person chose for an item on a server.
pub(crate) fn make_server_name(name: &OsStr) -> Result<OsString, ferro_core::Error> {
    match name.to_str() {
        Some(text)
            if !matches!(text, "" | "." | "..") && !text.contains(['/', '\\', '\0', UNUSABLE]) =>
        {
            Ok(store_name(text).into())
        }
        _ => Err(ferro_core::Error::BadName(name.to_os_string())),
    }
}

thread_local! {
    static IS_QUIET: Cell<bool> = const { Cell::new(false) };
}

/// `ssh2` panics on Windows if a server sends a name that is not UTF-8. Nothing is returned then,
/// and the message does not disturb the screen.
fn catch_bad_text<T>(step: impl FnOnce() -> T) -> Option<T> {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !IS_QUIET.get() {
                before(info);
            }
        }));
    });
    IS_QUIET.set(true);
    let result = catch_unwind(AssertUnwindSafe(step));
    IS_QUIET.set(false);
    result.ok()
}

/// The paths of the items in a folder, as far as the server is honest, and their attributes.
pub(crate) fn read_server_folder(
    sftp: &Sftp,
    folder: &Path,
) -> Result<Vec<(PathBuf, FileStat)>, ssh2::Error> {
    /// How libssh2 says that there are no more items.
    const END: ErrorCode = ErrorCode::Session(-16);
    let mut open = sftp.opendir(folder)?;
    let mut found = Vec::new();
    let mut unreadable = 0;
    loop {
        let (name, stat) = match catch_bad_text(|| open.readdir()) {
            Some(Ok((name, stat))) => (store_name(&name.to_string_lossy()), stat),
            Some(Err(e)) if e.code() == END => return Ok(found),
            Some(Err(e)) => return Err(e),
            None => {
                unreadable += 1;
                let nothing = FileStat {
                    size: None,
                    uid: None,
                    gid: None,
                    perm: None,
                    atime: None,
                    mtime: None,
                };
                (format!("{UNUSABLE} unreadable name {unreadable}"), nothing)
            }
        };
        if name != "." && name != ".." {
            found.push((folder.join(name), stat));
        }
    }
}

pub(crate) fn read_server_link(sftp: &Sftp, path: &Path) -> PathBuf {
    catch_bad_text(|| sftp.readlink(path)).and_then(Result::ok).unwrap_or_default()
}

/// The real path of an item, without links.
pub(crate) fn find_real_path(sftp: &Sftp, path: &Path) -> Result<PathBuf, ssh2::Error> {
    let fail = || ssh2::Error::new(ErrorCode::SFTP(4), "the path is not valid text");
    catch_bad_text(|| sftp.realpath(path)).unwrap_or_else(|| Err(fail()))
}
