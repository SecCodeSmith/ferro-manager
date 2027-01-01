//! The steps on Windows.
//!
//! Windows has no steps that start from an open folder, as Linux has. Instead every folder on the
//! way is checked and stays open without sharing its removal. While it is open, nobody can rename
//! or replace it, so the path of a step cannot lead somewhere else.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::os::windows::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use winsafe::co;

pub(crate) use super::windows_error::{Errno, describe, number_to_errno};
pub(crate) use super::windows_path::{
    BAD_NAME, Unit, blob_to_path, find_place_to_restore, find_real_folder, fold_name,
    is_at_or_below, is_case_change, is_inside_character, is_possible_name, is_same_path,
    name_to_units, path_to_blob, units_to_name,
};
use super::windows_path::{add_name, split_root, to_normal, to_verbatim};
use crate::fsx::{self, Ident, Io, Kind};

// Rights and flags for opening. Names and values are those of Windows.
const READ_DATA: u32 = 0x1;
const LIST_DIRECTORY: u32 = 0x1;
const ADD_FILE: u32 = 0x2;
const ADD_SUBDIRECTORY: u32 = 0x4;
const TRAVERSE: u32 = 0x20;
const READ_ATTRIBUTES: u32 = 0x80;
pub(super) const WRITE_ATTRIBUTES: u32 = 0x100;
const DELETE: u32 = 0x1_0000;
const SHARE_READ_WRITE: u32 = 0x1 | 0x2;
pub(super) const SHARE_ALL: u32 = SHARE_READ_WRITE | 0x4;
/// Opens a link itself and not its target.
const OPEN_REPARSE_POINT: u32 = 0x20_0000;
/// Needed to open folders.
const BACKUP_SEMANTICS: u32 = 0x200_0000;

const ATTRIBUTE_DIRECTORY: u32 = 0x10;
const ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const READ_ONLY: u32 = 0x1;
/// Read-only, hidden and system. These are the attributes that an item keeps.
pub(super) const KEPT_ATTRIBUTES: u32 = 0x1 | 0x2 | 0x4;

// The kind of an item in `Ident::mode`, with the numbers of Linux.
const MODE_FILE: u32 = 0o100_000;
const MODE_FOLDER: u32 = 0o040_000;
const MODE_LINK: u32 = 0o120_000;
const MODE_KIND: u32 = 0o170_000;

/// An open folder that steps start from.
#[derive(Debug)]
pub(crate) struct Dir {
    pub(super) path: PathBuf,
    /// The folder and all folders above it.
    _held: Vec<File>,
}

impl Dir {
    pub(super) fn path_of(&self, name: &OsStr) -> Io<PathBuf> {
        add_name(&self.path, name)
    }
}

/// An open item.
#[derive(Debug)]
pub(crate) struct Handle {
    pub(super) file: File,
    pub(super) path: PathBuf,
}

// ----- What an item is -----

pub(crate) fn mode_to_kind(mode: u32) -> Kind {
    match mode & MODE_KIND {
        MODE_FILE => Kind::File,
        MODE_FOLDER => Kind::Folder,
        MODE_LINK => Kind::Link,
        _ => Kind::Special,
    }
}

/// Same object right now, reached by any path. Unknown numbers are never the same.
pub(crate) fn is_same_object(a: &Ident, b: &Ident) -> bool {
    a.ino != 0 && a.dev == b.dev && a.ino == b.ino
}

/// Whether a new empty folder looks like one that a copy will fill. Windows folders are not
/// private until then, so only one without attributes is taken.
pub(crate) fn is_private_folder(ident: &Ident) -> bool {
    ident.mode & KEPT_ATTRIBUTES == 0
}

/// Links, junctions and mounted disks lead to another place, and Windows marks them for that.
/// Files of OneDrive and others also have extra data, but stay where they are. A folder with other
/// extra data is a link if its real path is elsewhere, or if nobody can tell.
fn is_link(file: &File, path: &Path) -> Io<bool> {
    let about = file.metadata()?;
    let attributes = about.file_attributes();
    if attributes & ATTRIBUTE_REPARSE_POINT == 0 || about.file_type().is_symlink() {
        return Ok(about.file_type().is_symlink());
    }
    Ok(attributes & ATTRIBUTE_DIRECTORY != 0 && !is_at_its_real_path(path))
}

fn is_at_its_real_path(path: &Path) -> bool {
    let real = |path: &Path| fs::canonicalize(path).ok();
    let expected = path.parent().and_then(real).zip(path.file_name());
    let expected = expected.and_then(|(parent, name)| add_name(&parent, name).ok());
    real(path).zip(expected).is_some_and(|(real, expected)| is_same_path(&real, &expected))
}

fn ident_of(file: &File, path: &Path) -> Io<Ident> {
    const UNIX_EPOCH: i64 = 116_444_736_000_000_000;
    const TICKS: i64 = 10_000_000;
    let info = winapi_util::file::information(file)?;
    let attributes = u32::try_from(info.file_attributes()).unwrap_or(0);
    let is_folder = attributes & ATTRIBUTE_DIRECTORY != 0;
    let kind = match is_link(file, path)? {
        true => MODE_LINK,
        false if is_folder => MODE_FOLDER,
        false => MODE_FILE,
    };
    let modified = info.last_write_time().unwrap_or(0).cast_signed() - UNIX_EPOCH;
    let dev = info.volume_serial_number();
    // Without a number, every item would look like the same one.
    let ino = if info.file_index() == u64::MAX { 0 } else { info.file_index() };
    Ok(Ident {
        dev,
        ino,
        mode: kind | attributes & KEPT_ATTRIBUTES,
        size: if kind == MODE_FILE { info.file_size() } else { 0 },
        mtime_s: modified.div_euclid(TICKS),
        mtime_ns: modified.rem_euclid(TICKS) * 100,
        links: info.number_of_links(),
        weak: ino == 0 || !has_lasting_numbers(path, dev),
    })
}

/// Only NTFS and ReFS on own disks promise the same item number later. The answer is kept,
/// because asking is slow.
fn has_lasting_numbers(path: &Path, serial: u64) -> bool {
    static KNOWN: Mutex<Option<HashMap<(OsString, u64), bool>>> = Mutex::new(None);
    let drive = path.components().next().map(|part| part.as_os_str().to_os_string());
    let key = (drive.unwrap_or_default(), serial);
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    *known.get_or_insert_default().entry(key).or_insert_with(|| {
        let Ok(root) = find_disk_root(path) else { return false };
        let mut name = String::new();
        let asked =
            winsafe::GetVolumeInformation(Some(&root), None, None, None, None, Some(&mut name));
        asked.is_ok()
            && matches!(name.as_str(), "NTFS" | "ReFS")
            && winsafe::GetDriveType(Some(&root)) != co::DRIVE::REMOTE
    })
}

pub(crate) fn read_ident(handle: &Handle) -> Io<Ident> {
    ident_of(&handle.file, &handle.path)
}

pub(crate) fn read_dir_ident(dir: &Dir) -> Io<Ident> {
    look_at(&dir.path).and_then(|handle| read_ident(&handle))
}

pub(crate) fn read_ident_at(dir: &Dir, name: &OsStr) -> Io<Ident> {
    look_at(&dir.path_of(name)?).and_then(|handle| read_ident(&handle))
}

/// The folder and every folder above it. A folder that the person may pass but not see is left
/// out, as on many network drives. Comparing the paths covers it.
pub(crate) fn read_idents_above(folder: &Path) -> Result<Vec<Ident>, (PathBuf, Errno)> {
    let mut above = Vec::new();
    for folder in folder.ancestors() {
        match open_dir(folder).and_then(|dir| read_dir_ident(&dir)) {
            Ok(ident) => above.push(ident),
            Err(Errno::ACCESS) => {}
            Err(e) => return Err((folder.to_path_buf(), e)),
        }
    }
    Ok(above)
}

// ----- Opening -----

/// Opens an item itself, also a folder or a link.
pub(super) fn open_itself(path: &Path, access: u32, share: u32) -> Io<File> {
    let flags = OPEN_REPARSE_POINT | BACKUP_SEMANTICS;
    let mut options = OpenOptions::new();
    Ok(options.access_mode(access).share_mode(share).custom_flags(flags).open(path)?)
}

/// Opens an item only for its details. This works for files that are in use too.
fn look_at(path: &Path) -> Io<Handle> {
    let file = open_itself(path, READ_ATTRIBUTES, SHARE_ALL)?;
    Ok(Handle { file, path: path.to_path_buf() })
}

/// Opens an absolute folder path for further steps, refusing links anywhere.
pub(crate) fn open_dir(path: &Path) -> Io<Dir> {
    let (mut path, names) = split_root(path)?;
    let mut held = vec![hold_folder(&path)?];
    let mut is_hidden = false;
    for (index, name) in names.iter().enumerate() {
        path = add_name(&path, name)?;
        match hold_folder(&path) {
            Ok(file) if is_link(&file, &path)? => {
                if !is_mounted_disk(&path) {
                    return Err(Errno::LOOP);
                }
                held.push(file);
            }
            Ok(file) => held.push(file),
            Err(Errno::ACCESS) if index + 1 < names.len() => is_hidden = true,
            Err(e) => return Err(e),
        }
    }
    if is_hidden && !has_no_links(&path) {
        return Err(Errno::ACCESS);
    }
    Ok(Dir { path, _held: held })
}

/// Opens a folder so that nobody can rename or remove it. Without the right to do that, or while
/// another program is about to remove it, it is only checked.
fn hold_folder(path: &Path) -> Io<File> {
    // Windows compares the sharing only for handles that can do more than read the attributes.
    let file = match open_itself(path, TRAVERSE | READ_ATTRIBUTES, SHARE_READ_WRITE) {
        Err(Errno::ACCESS | Errno::IN_USE) => open_itself(path, READ_ATTRIBUTES, SHARE_ALL)?,
        other => other?,
    };
    if file.metadata()?.file_attributes() & ATTRIBUTE_DIRECTORY == 0 {
        return Err(Errno::NOTDIR);
    }
    Ok(file)
}

/// For paths with a folder that the person may pass but not see: Windows knows the real path.
fn has_no_links(path: &Path) -> bool {
    let normal = to_normal(path);
    find_real_folder(&normal).is_ok_and(|real| is_same_path(&real, &normal))
}

/// A disk that is mounted in a folder looks like a junction, but it is a real place of its own.
pub(super) fn is_mounted_disk(path: &Path) -> bool {
    fs::read_link(path)
        .is_ok_and(|target| target.as_os_str().as_encoded_bytes().starts_with(br"\\?\Volume{"))
}

/// Opens an item for reading and never follows a link.
pub(crate) fn open_read(dir: &Dir, name: &OsStr) -> Io<Handle> {
    let path = dir.path_of(name)?;
    let itself = look_at(&path)?;
    let planned = read_ident(&itself)?;
    match planned.kind() {
        Kind::Link => Err(Errno::LOOP),
        Kind::Folder => {
            let file = open_itself(&path, LIST_DIRECTORY | READ_ATTRIBUTES, SHARE_ALL)?;
            Ok(Handle { file, path })
        }
        _ => {
            // Some files, such as deduplicated ones, have their content only when they are opened
            // in the usual way. That way follows links, so the item is compared.
            let access = READ_DATA | READ_ATTRIBUTES;
            let mut options = OpenOptions::new();
            let file = options.access_mode(access).share_mode(SHARE_ALL).open(&path)?;
            let opened = Handle { file, path };
            let now = read_ident(&opened)?;
            let is_same = if planned.ino == 0 { planned == now } else { planned.same_object(&now) };
            if is_same { Ok(opened) } else { Err(Errno::LOOP) }
        }
    }
}

/// Opens a folder whose details will be changed.
pub(crate) fn open_folder_to_change(dir: &Dir, name: &OsStr) -> Io<Handle> {
    let path = dir.path_of(name)?;
    let access = LIST_DIRECTORY | READ_ATTRIBUTES | WRITE_ATTRIBUTES;
    let handle = Handle { file: open_itself(&path, access, SHARE_ALL)?, path };
    if read_ident(&handle)?.is_dir() { Ok(handle) } else { Err(Errno::LOOP) }
}

/// Creates a file for reading and writing. An existing name is an error. Nobody can remove the
/// file while it is open.
pub(crate) fn create_file(dir: &Dir, name: &OsStr) -> Io<Handle> {
    let path = dir.path_of(name)?;
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true).share_mode(SHARE_READ_WRITE);
    Ok(Handle { file: options.open(&path)?, path })
}

/// The names in a folder, sorted.
pub(crate) fn list_names(path: &Path) -> Io<Vec<OsString>> {
    let dir = open_dir(path)?;
    let names = fs::read_dir(&dir.path)?.map(|entry| Ok(entry?.file_name()));
    let mut names = names.collect::<io::Result<Vec<_>>>()?;
    names.sort();
    Ok(names)
}

// ----- Flushing -----

/// Waits until a file is on storage.
pub(crate) fn flush(handle: &Handle) -> Io<()> {
    Ok(handle.file.sync_all()?)
}

/// Windows cannot flush a folder. NTFS keeps its own journal, and renames wait for it.
#[allow(clippy::unnecessary_wraps)]
pub(crate) fn flush_dir(_dir: &Dir) -> Io<()> {
    Ok(())
}

/// Like `flush_dir`, for a folder that is open for its details.
#[allow(clippy::unnecessary_wraps)]
pub(crate) fn flush_folder(_folder: &Handle) -> Io<()> {
    Ok(())
}

// ----- Changing -----

/// Creates a folder. It gets the permissions of the folder around it.
pub(crate) fn make_dir(dir: &Dir, name: &OsStr, _private: bool) -> Io<()> {
    Ok(fs::create_dir(dir.path_of(name)?)?)
}

/// Virus scanners and the search open new files for a moment, so an item in use is tried again.
fn with_patience<T>(mut step: impl FnMut() -> Io<T>) -> Io<T> {
    for wait in [10, 20, 40, 80, 160] {
        match step() {
            Err(Errno::IN_USE) => std::thread::sleep(Duration::from_millis(wait)),
            other => return other,
        }
    }
    step()
}

/// Renames without replacing, and waits until that is stored. A move to another disk is an error:
/// Windows would copy, and that could end half done.
fn move_file(from: &Path, to: &Path) -> Io<()> {
    let (Some(old), Some(new)) = (from.to_str(), to.to_str()) else {
        let is_folder = look_at(from).and_then(|handle| read_ident(&handle))?.is_dir();
        return Err(if is_folder { Errno::BROKEN_NAME } else { Errno::OPNOTSUPP });
    };
    with_patience(|| {
        let moved = winsafe::MoveFileEx(old, Some(new), co::MOVEFILE::WRITE_THROUGH);
        match moved.map_err(Errno::from) {
            Err(Errno::ACCESS) if is_folder_in_use(from, to) => Err(Errno::IN_USE),
            other => other,
        }
    })
}

/// Windows says "access denied" for a folder if a file inside it is open. This finds out whether
/// that is the reason.
fn is_folder_in_use(from: &Path, to: &Path) -> bool {
    let is_folder = look_at(from).and_then(|handle| read_ident(&handle)).is_ok_and(|i| i.is_dir());
    let may_add = |folder| open_itself(folder, ADD_SUBDIRECTORY, SHARE_ALL).is_ok();
    is_folder && open_itself(from, DELETE, SHARE_ALL).is_ok() && to.parent().is_some_and(may_add)
}

/// Renames in one step. A name that is in use is an error, unless it is the item itself in another
/// case.
pub(crate) fn rename_exclusive(old_dir: &Dir, old: &OsStr, new_dir: &Dir, new: &OsStr) -> Io<()> {
    move_file(&old_dir.path_of(old)?, &new_dir.path_of(new)?)
}

/// Renames and replaces a file that has the name, also a read-only one.
pub(crate) fn rename_over(old_dir: &Dir, old: &OsStr, new_dir: &Dir, new: &OsStr) -> Io<()> {
    let (from, to) = (old_dir.path_of(old)?, new_dir.path_of(new)?);
    if look_at(&to).and_then(|handle| read_ident(&handle)).is_ok_and(|ident| ident.is_dir()) {
        return Err(Errno::ISDIR);
    }
    let renamed = open_for_flushing(&from);
    with_patience(|| without_read_only(&to, || Ok(fs::rename(&from, &to)?)))?;
    // The name is a detail of the file, so this stores the rename too. Without it, a power cut
    // could bring back the old file after the source is already gone.
    renamed.map_or(Ok(()), |file| Ok(file.sync_all()?))
}

/// Opens a file with the right to flush it. Nothing is written. Links have nothing to flush.
fn open_for_flushing(path: &Path) -> Option<File> {
    const WRITE_DATA: u32 = 0x2;
    let itself = look_at(path).ok()?;
    if read_ident(&itself).ok()?.kind() != Kind::File {
        return None;
    }
    let open = || open_itself(path, WRITE_DATA, SHARE_ALL);
    let attributes = read_attributes(&itself).ok()?;
    if attributes & READ_ONLY == 0 {
        return open().ok();
    }
    // A handle stays usable when the file is read-only again.
    set_attributes(path, attributes & !READ_ONLY).ok()?;
    let file = open();
    let _ = set_attributes(path, attributes);
    file.ok()
}

/// Whether `rename_over` can replace an empty folder with another one.
pub(crate) const RENAMES_OVER_FOLDERS: bool = false;

pub(crate) fn hard_link(old_dir: &Dir, old: &OsStr, new_dir: &Dir, new: &OsStr) -> Io<()> {
    Ok(fs::hard_link(old_dir.path_of(old)?, new_dir.path_of(new)?)?)
}

/// Removes one item that is not a folder, or one empty folder. Of a link or a junction only the
/// link itself is removed.
pub(crate) fn remove_at(dir: &Dir, name: &OsStr, is_dir: bool) -> Io<()> {
    let path = dir.path_of(name)?;
    let itself = look_at(&path)?;
    match read_ident(&itself)?.kind() {
        Kind::Folder if !is_dir => return Err(Errno::ISDIR),
        Kind::File | Kind::Link if is_dir => return Err(Errno::NOTDIR),
        Kind::Link if is_mounted_disk(&path) => return Err(Errno::MOUNTED),
        _ => {}
    }
    remove_opened(itself)
}

/// Removes a temporary item of a job, in any state that a killed job can leave. A junction starts
/// as an empty folder.
pub(crate) fn remove_temporary_at(dir: &Dir, name: &OsStr) -> Io<()> {
    remove_opened(look_at(&dir.path_of(name)?)?)
}

fn remove_opened(Handle { file, path }: Handle) -> Io<()> {
    let is_folder = file.metadata()?.file_attributes() & ATTRIBUTE_DIRECTORY != 0;
    // An open handle would keep the name in use on some disks.
    drop(file);
    with_patience(|| {
        without_read_only(&path, || {
            let removed = if is_folder { fs::remove_dir(&path) } else { fs::remove_file(&path) };
            Ok(removed?)
        })
    })
}

/// Windows refuses to remove or replace a read-only item, but on Linux the folder decides. So the
/// attribute is taken away for the step, and comes back if the step fails.
fn without_read_only(path: &Path, step: impl Fn() -> Io<()>) -> Io<()> {
    let result = step();
    if result != Err(Errno::ACCESS) {
        return result;
    }
    let Ok(attributes) = look_at(path).and_then(|handle| read_attributes(&handle)) else {
        return result;
    };
    if attributes & READ_ONLY == 0 || set_attributes(path, attributes & !READ_ONLY).is_err() {
        return result;
    }
    let result = step();
    if result.is_err() {
        let _ = set_attributes(path, attributes);
    }
    result
}

pub(super) fn read_attributes(handle: &Handle) -> Io<u32> {
    Ok(handle.file.metadata()?.file_attributes())
}

/// Sets the attributes that a person can choose. Windows ignores or refuses the others.
pub(super) fn set_attributes(path: &Path, attributes: u32) -> Io<()> {
    use co::FILE_ATTRIBUTE as A;
    let known = [A::READONLY, A::HIDDEN, A::SYSTEM, A::ARCHIVE, A::NOT_CONTENT_INDEXED];
    let chosen = known.into_iter().filter(|known| attributes & known.raw() != 0);
    let chosen = chosen.reduce(|a, b| a | b).unwrap_or(A::NORMAL);
    let text = path.to_str().ok_or(Errno::BROKEN_NAME)?;
    Ok(winsafe::SetFileAttributes(text, chosen)?)
}

// ----- Questions about a place -----

/// The top folder of the disk that holds a path, such as `\\?\C:\`.
pub(super) fn find_disk_root(path: &Path) -> Io<String> {
    let verbatim = to_verbatim(path)?;
    // The function has room for a short path only. A disk is hardly ever mounted deeper than that.
    let is_short = |path: &&str| path.len() < 250;
    let text = verbatim.ancestors().filter_map(Path::to_str).find(is_short);
    if let Some(Ok(root)) = text.map(winsafe::GetVolumePathName) {
        return Ok(root);
    }
    let (root, _) = split_root(path)?;
    root.to_str().map(str::to_string).ok_or(Errno::BROKEN_NAME)
}

/// Two folders with the same answer are on one disk, so a rename between them is possible.
pub(crate) fn find_mount(path: &Path) -> Io<(u64, Option<u64>)> {
    let device = read_dir_ident(&open_dir(path)?)?.dev;
    // Copies of a virtual disk have the same serial number, so the place of the disk counts too.
    let mut hasher = DefaultHasher::new();
    find_disk_root(path)?.hash(&mut hasher);
    Ok((device, Some(hasher.finish())))
}

/// Whether the disk of a path is there. Otherwise its items would look removed.
pub(crate) fn is_disk_present(path: &Path) -> bool {
    let root = split_root(path).and_then(|(root, _)| look_at(&root));
    matches!(root, Ok(_) | Err(Errno::ACCESS | Errno::INVAL))
}

pub(crate) fn read_free_space(path: &Path) -> Io<u64> {
    let dir = open_dir(path)?;
    let text = dir.path.ancestors().find_map(Path::to_str).ok_or(Errno::BROKEN_NAME)?;
    let mut free = 0;
    let folder = format!("{}\\", text.trim_end_matches('\\'));
    winsafe::GetDiskFreeSpaceEx(Some(&folder), Some(&mut free), None, None)?;
    Ok(free)
}

/// Whether the user can do something with an item now. Nothing is changed.
fn check_access(path: &Path, access: u32) -> Io<()> {
    let (dir, name) = fsx::open_parent(path)?;
    open_itself(&dir.path_of(name)?, access, SHARE_ALL).map(drop)
}

/// Whether the user can read a file, and no other program keeps it for itself.
pub(crate) fn check_readable(path: &Path) -> Io<()> {
    check_access(path, READ_DATA)
}

/// Whether the user can rename or remove an item, and no other program uses it.
pub(crate) fn check_removable(path: &Path) -> Io<()> {
    check_access(path, DELETE)
}

/// Whether the user can add names in a folder. At the top of a system disk most people can add
/// only folders.
pub(crate) fn check_writable(path: &Path) -> Io<()> {
    let dir = open_dir(path)?;
    open_itself(&dir.path, ADD_FILE, SHARE_ALL)
        .or_else(|_| open_itself(&dir.path, ADD_SUBDIRECTORY, SHARE_ALL))
        .map(drop)
}

// ----- Own data -----

/// Creates a folder and its missing parents. Windows makes the profile of the person private, and
/// everything in it gets these permissions.
pub(crate) fn create_private_folders(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)
}

/// Opens a file for appending and creates it if needed.
pub(crate) fn open_private_file(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

/// Opens a lock file and creates it if needed.
pub(crate) fn open_lock_file(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).truncate(false).write(true).open(path)
}

/// Locks a file for this process. `false` if another one has it. Windows releases the lock when
/// the process dies.
pub(crate) fn try_lock(file: &File) -> io::Result<bool> {
    match file.try_lock() {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

pub(crate) fn unlock(file: &File) {
    let _ = file.unlock();
}

/// The folder for the journal of the current user.
pub(crate) fn find_state_folder() -> Option<PathBuf> {
    let absolute = |path: &PathBuf| path.is_absolute();
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(absolute);
    let profile = || Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(r"AppData\Local"));
    Some(local.or_else(profile).filter(absolute)?.join("Ferro"))
}

/// Every drive has its own Recycle Bin, so there is no home trash.
#[allow(clippy::unnecessary_wraps)]
pub(crate) fn find_home_trash() -> Option<PathBuf> {
    Some(PathBuf::new())
}

/// Whether a link leads to a folder. Windows has two kinds of links.
pub(super) fn is_folder_link(path: &Path) -> Io<bool> {
    Ok(fs::symlink_metadata(path)?.file_type().is_symlink_dir())
}
