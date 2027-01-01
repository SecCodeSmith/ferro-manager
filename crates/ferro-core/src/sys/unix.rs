//! The steps on Linux. Every step works through open folder handles and never follows a symbolic
//! link, so a swapped folder cannot lead a job somewhere else.

use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::fs::{DirBuilder, File, OpenOptions};
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

use rustix::fs::{
    Access, AtFlags, CWD, FileType, FlockOperation, Mode, OFlags, RenameFlags, ResolveFlags, Stat,
    StatxFlags, accessat, flock, fstat, fstatfs, fstatvfs, fsync, linkat, mkdirat, openat, openat2,
    renameat, renameat_with, statat, statx, unlinkat,
};
pub(crate) use rustix::io::Errno;

use crate::fsx::{Ident, Io, Kind};

/// An open folder that steps start from.
pub(crate) type Dir = OwnedFd;
/// An open item.
pub(crate) type Handle = OwnedFd;

// ----- Errors -----

/// The error with the number that a test wants.
pub(crate) fn number_to_errno(number: i32) -> Errno {
    Errno::from_raw_os_error(number)
}

pub(crate) fn io_to_errno(error: &io::Error) -> Errno {
    error.raw_os_error().map_or(Errno::IO, Errno::from_raw_os_error)
}

pub(crate) fn describe(errno: Errno) -> String {
    io::Error::from(errno).to_string()
}

// ----- What an item is -----

#[allow(clippy::unnecessary_cast)] // field types differ between architectures
fn stat_to_ident(stat: &Stat, weak: bool) -> Ident {
    Ident {
        dev: stat.st_dev as u64,
        ino: stat.st_ino as u64,
        mode: stat.st_mode as u32,
        size: stat.st_size as u64,
        mtime_s: stat.st_mtime as i64,
        mtime_ns: stat.st_mtime_nsec as i64,
        links: stat.st_nlink as u64,
        weak,
    }
}

pub(crate) fn mode_to_kind(mode: u32) -> Kind {
    match FileType::from_raw_mode(mode) {
        FileType::RegularFile => Kind::File,
        FileType::Directory => Kind::Folder,
        FileType::Symlink => Kind::Link,
        _ => Kind::Special,
    }
}

/// Same object right now, reached by any path.
pub(crate) fn is_same_object(a: &Ident, b: &Ident) -> bool {
    a.dev == b.dev && a.ino == b.ino
}

/// Whether a new empty folder looks like one that a copy will fill: it is private until then.
pub(crate) fn is_private_folder(ident: &Ident) -> bool {
    ident.mode & 0o777 == 0o700
}

/// FAT, exFAT and FUSE do not promise the same inode number after a remount.
fn weak_inodes(fd: impl AsFd) -> bool {
    #[allow(clippy::unnecessary_cast)]
    fstatfs(fd).is_ok_and(|fs| matches!(fs.f_type as u64, 0x4d44 | 0x2011_bab0 | 0x6573_5546))
}

pub(crate) fn read_ident(fd: impl AsFd) -> Io<Ident> {
    Ok(stat_to_ident(&fstat(&fd)?, weak_inodes(&fd)))
}

pub(crate) fn read_dir_ident(dir: &Dir) -> Io<Ident> {
    read_ident(dir)
}

pub(crate) fn read_ident_at(dir: &Dir, name: &OsStr) -> Io<Ident> {
    let stat = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
    Ok(stat_to_ident(&stat, weak_inodes(dir)))
}

/// The folder and every folder above it.
pub(crate) fn read_idents_above(folder: &Path) -> Result<Vec<Ident>, (PathBuf, Errno)> {
    let mut above = Vec::new();
    for folder in folder.ancestors() {
        let ident = open_dir(folder).and_then(read_ident);
        above.push(ident.map_err(|e| (folder.to_path_buf(), e))?);
    }
    Ok(above)
}

// ----- Opening -----

pub(super) const FOLDER: OFlags = OFlags::DIRECTORY.union(OFlags::CLOEXEC).union(OFlags::NOFOLLOW);

/// Opens an absolute folder path as a handle for further steps, refusing symbolic links anywhere.
pub(crate) fn open_dir(path: &Path) -> Io<Dir> {
    let flags = FOLDER | OFlags::PATH;
    match openat2(CWD, path, flags, Mode::empty(), ResolveFlags::NO_SYMLINKS) {
        // Old kernels and some sandboxes do not have this call.
        Err(Errno::NOSYS | Errno::PERM) => walk_dir(path, flags),
        other => other,
    }
}

fn walk_dir(path: &Path, flags: OFlags) -> Io<Dir> {
    let mut dir = openat(CWD, "/", flags, Mode::empty())?;
    for part in path.components() {
        match part {
            Component::RootDir => {}
            Component::Normal(name) => dir = openat(&dir, name, flags, Mode::empty())?,
            _ => return Err(Errno::INVAL),
        }
    }
    Ok(dir)
}

/// Opens an item for reading. It never blocks on a named pipe and never follows a link.
pub(crate) fn open_read(dir: &Dir, name: &OsStr) -> Io<Handle> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    openat(dir, name, flags, Mode::empty())
}

/// Opens a folder whose details will be changed.
pub(crate) fn open_folder_to_change(dir: &Dir, name: &OsStr) -> Io<Handle> {
    open_read(dir, name)
}

/// Creates a private file for reading and writing. An existing name is an error.
pub(crate) fn create_file(dir: &Dir, name: &OsStr) -> Io<Handle> {
    let flags = OFlags::CREATE | OFlags::EXCL | OFlags::RDWR | OFlags::CLOEXEC;
    openat(dir, name, flags, Mode::RUSR | Mode::WUSR)
}

/// The names in a folder, sorted by bytes.
pub(crate) fn list_names(path: &Path) -> Io<Vec<OsString>> {
    let dir = open_dir(path)?;
    let dir = openat(&dir, ".", FOLDER | OFlags::RDONLY, Mode::empty())?;
    let mut names = Vec::new();
    for entry in rustix::fs::Dir::read_from(&dir)? {
        let entry = entry?;
        let name = entry.file_name().to_bytes();
        if name != b"." && name != b".." {
            names.push(OsString::from_vec(name.to_vec()));
        }
    }
    names.sort();
    Ok(names)
}

// ----- Flushing -----

/// Waits until a file is on storage.
pub(crate) fn flush(file: &Handle) -> Io<()> {
    fsync(file)
}

/// Writes a folder's entries to storage. Folders that cannot be opened for reading are left to
/// the kernel.
pub(crate) fn flush_dir(dir: &Dir) -> Io<()> {
    match openat(dir, ".", FOLDER | OFlags::RDONLY, Mode::empty()) {
        Ok(fd) => match fsync(fd) {
            Err(Errno::INVAL | Errno::OPNOTSUPP) => Ok(()),
            other => other,
        },
        Err(Errno::ACCESS) => Ok(()),
        Err(e) => Err(e),
    }
}

/// Like `flush_dir`, for a folder that is open for its details.
pub(crate) fn flush_folder(folder: &Handle) -> Io<()> {
    flush_dir(folder)
}

// ----- Changing -----

/// Creates a folder. A private one is open to the person only, others get the usual permissions.
pub(crate) fn make_dir(dir: &Dir, name: &OsStr, private: bool) -> Io<()> {
    let mode = if private { Mode::RWXU } else { Mode::RWXU | Mode::RWXG | Mode::RWXO };
    mkdirat(dir, name, mode)
}

/// Renames in one step. A name that is in use is an error.
pub(crate) fn rename_exclusive(old_dir: &Dir, old: &OsStr, new_dir: &Dir, new: &OsStr) -> Io<()> {
    renameat_with(old_dir, old, new_dir, new, RenameFlags::NOREPLACE)
}

/// Renames and replaces a file or an empty folder that has the name.
pub(crate) fn rename_over(old_dir: &Dir, old: &OsStr, new_dir: &Dir, new: &OsStr) -> Io<()> {
    renameat(old_dir, old, new_dir, new)
}

/// Whether `rename_over` can replace an empty folder with another one.
pub(crate) const RENAMES_OVER_FOLDERS: bool = true;

pub(crate) fn hard_link(old_dir: &Dir, old: &OsStr, new_dir: &Dir, new: &OsStr) -> Io<()> {
    linkat(old_dir, old, new_dir, new, AtFlags::empty())
}

/// Removes one item that is not a folder, or one empty folder.
pub(crate) fn remove_at(dir: &Dir, name: &OsStr, is_dir: bool) -> Io<()> {
    unlinkat(dir, name, if is_dir { AtFlags::REMOVEDIR } else { AtFlags::empty() })
}

/// Removes a temporary item of a job, in any state that a killed job can leave.
pub(crate) fn remove_temporary_at(dir: &Dir, name: &OsStr) -> Io<()> {
    remove_at(dir, name, false)
}

// ----- Questions about a place -----

/// The real path of a folder, without links.
pub(crate) fn find_real_folder(path: &Path) -> Io<PathBuf> {
    path.canonicalize().map_err(|e| io_to_errno(&e))
}

/// The place for an item from the trash. Other programs write the path as the person saw it.
pub(crate) fn find_place_to_restore(original: PathBuf) -> PathBuf {
    original
}

/// Two folders with the same answer are on one mount, so a rename between them is possible.
pub(crate) fn find_mount(path: &Path) -> Io<(u64, Option<u64>)> {
    let dir = open_dir(path)?;
    let device = read_ident(&dir)?.dev;
    let id = statx(&dir, "", AtFlags::EMPTY_PATH, StatxFlags::MNT_ID)
        .ok()
        .filter(|x| x.stx_mask & StatxFlags::MNT_ID.bits() != 0)
        .map(|x| x.stx_mnt_id);
    Ok((device, id))
}

/// Whether the disk of a path is there. A missing mount cannot be told from an empty folder.
pub(crate) fn is_disk_present(_path: &Path) -> bool {
    true
}

pub(crate) fn read_free_space(path: &Path) -> Io<u64> {
    open_dir(path).and_then(fstatvfs).map(|fs| fs.f_bavail * fs.f_frsize)
}

/// Whether the user can read a file.
pub(crate) fn check_readable(path: &Path) -> Io<()> {
    let (dir, name) = crate::fsx::open_parent(path)?;
    accessat(dir, name, Access::READ_OK, AtFlags::EACCESS)
}

/// Whether the user can add and remove names in a folder.
pub(crate) fn check_writable(path: &Path) -> Io<()> {
    accessat(open_dir(path)?, ".", Access::WRITE_OK | Access::EXEC_OK, AtFlags::EACCESS)
}

/// Whether the user can rename or remove an item.
pub(crate) fn check_removable(path: &Path) -> Io<()> {
    path.parent().map_or(Ok(()), check_writable)
}

// ----- Names and paths -----

pub(crate) const BAD_NAME: &str = "it is empty, a dot or two, or has a slash";

/// Whether an item can have this name.
pub(crate) fn is_possible_name(name: &OsStr) -> bool {
    let bytes = name.as_bytes();
    !matches!(bytes, b"" | b"." | b"..") && !bytes.contains(&b'/') && !bytes.contains(&0)
}

/// What the length of a name is counted in.
pub(crate) type Unit = u8;

pub(crate) fn name_to_units(name: &OsStr) -> Vec<Unit> {
    name.as_bytes().to_vec()
}

pub(crate) fn units_to_name(units: Vec<Unit>) -> OsString {
    OsString::from_vec(units)
}

/// Whether a name cut before this unit would have half a character at its end.
pub(crate) fn is_inside_character(unit: Unit) -> bool {
    unit & 0xC0 == 0x80
}

/// Equal for two names that mean the same item here.
pub(crate) fn fold_name(name: &OsStr) -> Vec<Unit> {
    name_to_units(name)
}

/// Whether two paths are equal for this system.
pub(crate) fn is_same_path(a: &Path, b: &Path) -> bool {
    a == b
}

/// Whether `path` is `folder` or below it.
pub(crate) fn is_at_or_below(path: &Path, folder: &Path) -> bool {
    path.starts_with(folder)
}

/// Whether both paths are one item and only the case of its name differs. Here these are two names.
pub(crate) fn is_case_change(_from: &Path, _to: &Path) -> bool {
    false
}

// ----- Own data -----

pub(crate) fn path_to_blob(path: &Path) -> Cow<'_, [u8]> {
    path.as_os_str().as_bytes().into()
}

pub(crate) fn blob_to_path(bytes: Vec<u8>) -> PathBuf {
    OsString::from_vec(bytes).into()
}

/// Creates a folder and its missing parents, private to the user.
pub(crate) fn create_private_folders(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

/// Opens a file for appending, creates it if needed, and makes it private.
pub(crate) fn open_private_file(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new().create(true).append(true).mode(0o600).open(path)?;
    if file.metadata()?.permissions().mode() & 0o077 != 0 {
        file.set_permissions(PermissionsExt::from_mode(0o600))?;
    }
    Ok(file)
}

/// Opens a lock file and creates it if needed.
pub(crate) fn open_lock_file(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(path)
}

/// Locks a file for this process. `false` if another one has it. The kernel releases the lock when
/// the process dies.
pub(crate) fn try_lock(file: &File) -> io::Result<bool> {
    match flock(file, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(true),
        Err(Errno::WOULDBLOCK) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn unlock(file: &File) {
    let _ = flock(file, FlockOperation::Unlock);
}

/// A folder from the environment, following the XDG rules.
fn xdg(variable: &str, fallback: &str) -> Option<PathBuf> {
    let usable = |value: &OsStr| Path::new(value).is_absolute();
    std::env::var_os(variable)
        .filter(|value| usable(value))
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(fallback)))
        .filter(|path| path.is_absolute())
}

/// The folder for the journal of the current user.
pub(crate) fn find_state_folder() -> Option<PathBuf> {
    Some(xdg("XDG_STATE_HOME", ".local/state")?.join("ferro"))
}

/// The home trash of the current user.
pub(crate) fn find_home_trash() -> Option<PathBuf> {
    let data = xdg("XDG_DATA_HOME", ".local/share")?;
    // Trash steps refuse links in folders, so a linked home folder is resolved here.
    Some(std::fs::canonicalize(&data).unwrap_or(data).join("Trash"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ways_to_open_a_folder_refuse_links() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().canonicalize().expect("path");
        std::fs::create_dir(root.join("real")).expect("mkdir");
        std::os::unix::fs::symlink("real", root.join("link")).expect("link");
        for open in [open_dir, |p: &Path| walk_dir(p, FOLDER | OFlags::PATH)] {
            assert!(open(&root.join("real")).is_ok());
            assert!(open(&root.join("link")).is_err());
        }
    }
}
