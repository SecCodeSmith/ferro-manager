//! Low-level file system steps. Every step works through open folder handles and never follows
//! a symbolic link, so a swapped folder cannot lead a job somewhere else.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use rustix::fs::{
    AtFlags, CWD, Dir, FileType, Mode, OFlags, RenameFlags, ResolveFlags, Stat, fstat, fstatfs,
    fsync, linkat, mkdirat, openat, openat2, renameat, renameat_with, statat, unlinkat,
};
use rustix::io::Errno;

pub(crate) type Io<T> = Result<T, Errno>;

type ProbeFn = dyn Fn(&str, &Path) -> Option<i32> + Send + Sync;

/// Named stops before and after every step. Tests use them to kill the process, to change files
/// behind the job's back, or to return an operating system error.
#[derive(Clone, Default)]
pub struct Probe(Option<Arc<ProbeFn>>);

impl Probe {
    /// Calls `f` with the stop's name and the affected path. A returned number is used as the
    /// step's error (`errno`).
    pub fn new(f: impl Fn(&str, &Path) -> Option<i32> + Send + Sync + 'static) -> Self {
        Self(Some(Arc::new(f)))
    }

    pub(crate) fn hit(&self, name: &str, path: &Path) -> Io<()> {
        match self.0.as_ref().and_then(|f| f(name, path)) {
            Some(code) => Err(Errno::from_raw_os_error(code)),
            None => Ok(()),
        }
    }
}

impl fmt::Debug for Probe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0.is_some() { "Probe(set)" } else { "Probe" })
    }
}

/// What an item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A regular file.
    File,
    /// A folder.
    Folder,
    /// A symbolic link.
    Link,
    /// A device, socket or named pipe.
    Special,
}

/// The details that tell whether an item is still the same one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Ident {
    pub dev: u64,
    pub ino: u64,
    pub mode: u32,
    pub size: u64,
    pub mtime_s: i64,
    pub mtime_ns: i64,
    pub links: u64,
    /// The file system invents inode numbers, so they cannot be compared later.
    pub weak: bool,
}

impl Ident {
    #[allow(clippy::unnecessary_cast)] // field types differ between architectures
    pub fn new(stat: &Stat, weak: bool) -> Self {
        Self {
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

    pub fn kind(&self) -> Kind {
        match FileType::from_raw_mode(self.mode) {
            FileType::RegularFile => Kind::File,
            FileType::Directory => Kind::Folder,
            FileType::Symlink => Kind::Link,
            _ => Kind::Special,
        }
    }

    pub fn is_dir(&self) -> bool {
        self.kind() == Kind::Folder
    }

    /// Same object right now, reached by any path.
    pub fn same_object(&self, other: &Self) -> bool {
        self.dev == other.dev && self.ino == other.ino
    }

    /// Same item with unchanged content. Device numbers are left out on purpose, because they
    /// can change when a disk is mounted again and the journal outlives that.
    pub fn unchanged(&self, now: &Self) -> bool {
        self.kind() == now.kind()
            && (self.weak || now.weak || self.ino == now.ino)
            && (self.is_dir()
                || (self.size, self.mtime_s, self.mtime_ns)
                    == (now.size, now.mtime_s, now.mtime_ns))
    }
}

/// FAT, exFAT and FUSE do not promise the same inode number after a remount.
fn weak_inodes(fd: impl AsFd) -> bool {
    #[allow(clippy::unnecessary_cast)]
    fstatfs(fd).is_ok_and(|fs| matches!(fs.f_type as u64, 0x4d44 | 0x2011_bab0 | 0x6573_5546))
}

pub(crate) fn read_ident(fd: impl AsFd) -> Io<Ident> {
    Ok(Ident::new(&fstat(&fd)?, weak_inodes(&fd)))
}

pub(crate) fn read_ident_at(dir: impl AsFd, name: &OsStr) -> Io<Ident> {
    let stat = statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
    Ok(Ident::new(&stat, weak_inodes(&dir)))
}

/// The item at a path, without following a link in any part of the path.
pub(crate) fn read_ident_of_path(path: &Path) -> Io<Ident> {
    let (dir, name) = open_parent(path)?;
    read_ident_at(dir, name)
}

/// `None` if nothing is there.
pub(crate) fn find_ident(path: &Path) -> Io<Option<Ident>> {
    match read_ident_of_path(path) {
        Ok(found) => Ok(Some(found)),
        Err(Errno::NOENT) => Ok(None),
        Err(e) => Err(e),
    }
}

const FOLDER: OFlags = OFlags::DIRECTORY.union(OFlags::CLOEXEC).union(OFlags::NOFOLLOW);

/// Opens an absolute folder path as a handle for further steps, refusing symbolic links anywhere.
pub(crate) fn open_dir(path: &Path) -> Io<OwnedFd> {
    let flags = FOLDER | OFlags::PATH;
    match openat2(CWD, path, flags, Mode::empty(), ResolveFlags::NO_SYMLINKS) {
        // Old kernels and some sandboxes do not have this call.
        Err(Errno::NOSYS | Errno::PERM) => walk_dir(path, flags),
        other => other,
    }
}

fn walk_dir(path: &Path, flags: OFlags) -> Io<OwnedFd> {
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

pub(crate) fn split_parent_and_name(path: &Path) -> Io<(&Path, &OsStr)> {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) if path.is_absolute() => Ok((parent, name)),
        _ => Err(Errno::INVAL),
    }
}

pub(crate) fn open_parent(path: &Path) -> Io<(OwnedFd, &OsStr)> {
    let (parent, name) = split_parent_and_name(path)?;
    Ok((open_dir(parent)?, name))
}

/// Opens an item for reading. It never blocks on a named pipe and never follows a link.
pub(crate) fn open_read(dir: impl AsFd, name: &OsStr) -> Io<OwnedFd> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    openat(dir, name, flags, Mode::empty())
}

/// The names in a folder, sorted by bytes.
pub(crate) fn list_names(path: &Path) -> Io<Vec<OsString>> {
    let dir = open_dir(path)?;
    let dir = openat(&dir, ".", FOLDER | OFlags::RDONLY, Mode::empty())?;
    let mut names = Vec::new();
    for entry in Dir::read_from(&dir)? {
        let entry = entry?;
        let name = entry.file_name().to_bytes();
        if name != b"." && name != b".." {
            names.push(OsString::from_vec(name.to_vec()));
        }
    }
    names.sort();
    Ok(names)
}

/// Writes a folder's entries to storage. Folders that cannot be opened for reading are left to
/// the kernel.
pub(crate) fn flush_dir(dir: impl AsFd) -> Io<()> {
    match openat(dir, ".", FOLDER | OFlags::RDONLY, Mode::empty()) {
        Ok(fd) => match fsync(fd) {
            Err(Errno::INVAL | Errno::OPNOTSUPP) => Ok(()),
            other => other,
        },
        Err(Errno::ACCESS) => Ok(()),
        Err(e) => Err(e),
    }
}

/// Creates a folder and its missing parents, private to the user.
pub(crate) fn make_dirs(path: &Path) -> Io<()> {
    if open_dir(path).is_ok() {
        return Ok(());
    }
    let (parent, name) = split_parent_and_name(path)?;
    make_dirs(parent)?;
    let dir = open_dir(parent)?;
    match mkdirat(&dir, name, Mode::RWXU) {
        Ok(()) => flush_dir(dir),
        Err(Errno::EXIST) => open_dir(path).map(drop),
        Err(e) => Err(e),
    }
}

pub(crate) enum Renamed {
    Done,
    /// The new name is in use. Nothing was changed.
    Exists,
    /// The file system can neither rename exclusively nor make hard links.
    NoSafeWay,
}

/// Renames an item and never replaces another one.
///
/// `reserve` allows the last resort for file systems without a safe way: take the final name with
/// an empty file first, then rename over that file.
pub(crate) fn rename_without_replacing(
    probe: &Probe,
    from: &Path,
    to: &Path,
    is_dir: bool,
    reserve: bool,
) -> Io<Renamed> {
    let (old_dir, old) = open_parent(from)?;
    let (new_dir, new) = open_parent(to)?;
    let exclusive = probe
        .hit("rename.exclusive", to)
        .and_then(|()| renameat_with(&old_dir, old, &new_dir, new, RenameFlags::NOREPLACE));
    match exclusive {
        Ok(()) => {
            flush_both_folders(&new_dir, &old_dir)?;
            return Ok(Renamed::Done);
        }
        Err(Errno::EXIST) => return Ok(Renamed::Exists),
        Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {}
        Err(e) => return Err(e),
    }

    if is_dir {
        // A plain rename can replace an empty folder only, so an own empty folder is a safe way.
        match mkdirat(&new_dir, new, Mode::RWXU) {
            Ok(()) => {}
            Err(Errno::EXIST) => return Ok(Renamed::Exists),
            Err(e) => return Err(e),
        }
        if let Err(e) = renameat(&old_dir, old, &new_dir, new) {
            let _ = unlinkat(&new_dir, new, AtFlags::REMOVEDIR);
            return Err(e);
        }
    } else {
        let link = probe
            .hit("rename.link", to)
            .and_then(|()| linkat(&old_dir, old, &new_dir, new, AtFlags::empty()));
        match link {
            Ok(()) => {
                flush_dir(&new_dir)?;
                probe.hit("rename.linked", to)?;
                unlinkat(&old_dir, old, AtFlags::empty())?;
            }
            Err(Errno::EXIST) => return Ok(Renamed::Exists),
            Err(Errno::PERM | Errno::OPNOTSUPP | Errno::NOSYS | Errno::MLINK | Errno::INVAL) => {
                if !reserve {
                    return Ok(Renamed::NoSafeWay);
                }
                let flags = OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC;
                match openat(&new_dir, new, flags, Mode::RUSR | Mode::WUSR) {
                    Ok(_) => {}
                    Err(Errno::EXIST) => return Ok(Renamed::Exists),
                    Err(e) => return Err(e),
                }
                probe.hit("rename.reserved", to)?;
                if let Err(e) = renameat(&old_dir, old, &new_dir, new) {
                    let _ = unlinkat(&new_dir, new, AtFlags::empty());
                    return Err(e);
                }
            }
            Err(e) => return Err(e),
        }
    }
    flush_both_folders(&new_dir, &old_dir)?;
    Ok(Renamed::Done)
}

pub(crate) fn flush_both_folders(new_dir: &OwnedFd, old_dir: &OwnedFd) -> Io<()> {
    flush_dir(new_dir)?;
    flush_dir(old_dir)
}

/// Removes one item that is not a folder, or one empty folder.
pub(crate) fn remove(path: &Path, is_dir: bool) -> Io<()> {
    let (dir, name) = open_parent(path)?;
    let flags = if is_dir { AtFlags::REMOVEDIR } else { AtFlags::empty() };
    unlinkat(&dir, name, flags)?;
    flush_dir(dir)
}

/// `report.pdf` becomes `report (2).pdf`. Works on bytes, and keeps the name within 255 bytes
/// after adding `reserve` more.
pub fn numbered(name: &OsStr, number: u32, is_dir: bool, reserve: usize) -> OsString {
    let bytes = name.as_bytes();
    let mut cut = bytes.len();
    if !is_dir && let Some(dot) = bytes.iter().rposition(|b| *b == b'.').filter(|dot| *dot > 0) {
        cut = dot;
        if bytes[..dot].ends_with(b".tar") && dot > 4 {
            cut = dot - 4;
        }
    }
    let (mut stem, mut ending) = bytes.split_at(cut);
    if ending.len() > 64 {
        (stem, ending) = (bytes, &[]);
    }
    let middle = if number < 2 { String::new() } else { format!(" ({number})") };
    let room = 255 - reserve - ending.len() - middle.len();
    if stem.len() > room {
        // Do not cut a UTF-8 character in half.
        let mut end = room;
        while end > 0 && stem[end] & 0xC0 == 0x80 {
            end -= 1;
        }
        stem = &stem[..end];
    }
    OsString::from_vec([stem, middle.as_bytes(), ending].concat())
}

/// The first free numbered name next to `path`.
pub(crate) fn free_name(path: &Path, is_dir: bool) -> Io<PathBuf> {
    let (parent, name) = split_parent_and_name(path)?;
    let dir = open_dir(parent)?;
    for number in 2..u32::MAX {
        let candidate = numbered(name, number, is_dir, 0);
        if read_ident_at(&dir, &candidate) == Err(Errno::NOENT) {
            return Ok(parent.join(candidate));
        }
    }
    Err(Errno::EXIST)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format_number(name: &str, is_dir: bool) -> String {
        numbered(OsStr::new(name), 2, is_dir, 0).into_string().expect("UTF-8")
    }

    #[test]
    fn numbers_go_before_the_ending() {
        assert_eq!(format_number("report.pdf", false), "report (2).pdf");
        assert_eq!(format_number("a.tar.gz", false), "a (2).tar.gz");
        assert_eq!(format_number(".profile", false), ".profile (2)");
        assert_eq!(format_number("v1.2", true), "v1.2 (2)");
    }

    #[test]
    fn long_names_stay_within_the_limit() {
        let long = "ż".repeat(125) + ".txt";
        let short = format_number(&long, false);
        assert!(short.len() <= 255 && short.ends_with(" (2).txt"));
    }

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
