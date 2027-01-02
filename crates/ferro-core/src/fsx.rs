//! Steps on files that are the same on every system, built from the ones in [`crate::sys`].

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::sys::{self, Dir, Errno, Unit};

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
            Some(code) => Err(sys::number_to_errno(code)),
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
    /// A symbolic link. On Windows also a junction.
    Link,
    /// A device, socket or named pipe.
    Special,
}

/// The details that tell whether an item is still the same one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Ident {
    /// The disk.
    pub dev: u64,
    /// The number of the item on its disk.
    pub ino: u64,
    /// The kind and the permissions. On Windows the attributes take the place of the permissions.
    pub mode: u32,
    pub size: u64,
    pub mtime_s: i64,
    pub mtime_ns: i64,
    pub links: u64,
    /// The file system invents item numbers, so they cannot be compared later.
    pub weak: bool,
}

impl Ident {
    pub fn kind(&self) -> Kind {
        sys::mode_to_kind(self.mode)
    }

    pub fn is_dir(&self) -> bool {
        self.kind() == Kind::Folder
    }

    /// Same object right now, reached by any path.
    pub fn same_object(&self, other: &Self) -> bool {
        sys::is_same_object(self, other)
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

/// The item at a path, without following a link in any part of the path.
pub(crate) fn read_ident_of_path(path: &Path) -> Io<Ident> {
    let (dir, name) = open_parent(path)?;
    sys::read_ident_at(&dir, name)
}

/// `None` if nothing is there.
pub(crate) fn find_ident(path: &Path) -> Io<Option<Ident>> {
    match read_ident_of_path(path) {
        Ok(found) => Ok(Some(found)),
        Err(Errno::NOENT) => Ok(None),
        Err(e) => Err(e),
    }
}

pub(crate) fn split_parent_and_name(path: &Path) -> Io<(&Path, &OsStr)> {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) if path.is_absolute() => Ok((parent, name)),
        _ => Err(Errno::INVAL),
    }
}

pub(crate) fn open_parent(path: &Path) -> Io<(Dir, &OsStr)> {
    let (parent, name) = split_parent_and_name(path)?;
    Ok((sys::open_dir(parent)?, name))
}

/// Creates a folder and its missing parents, private to the user.
pub(crate) fn make_dirs(path: &Path) -> Io<()> {
    if sys::open_dir(path).is_ok() {
        return Ok(());
    }
    let (parent, name) = split_parent_and_name(path)?;
    make_dirs(parent)?;
    let dir = sys::open_dir(parent)?;
    match sys::make_dir(&dir, name, true) {
        Ok(()) => sys::flush_dir(&dir),
        Err(Errno::EXIST) => sys::open_dir(path).map(drop),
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
    let (old_dir, _) = open_parent(from)?;
    let (new_dir, _) = open_parent(to)?;
    let renamed = rename_without_flushing(probe, from, to, is_dir, reserve)?;
    if let Renamed::Done = renamed {
        flush_both_folders(&new_dir, &old_dir)?;
    }
    Ok(renamed)
}

/// Like `rename_without_replacing`, but the caller has to flush both folders.
pub(crate) fn rename_without_flushing(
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
        .and_then(|()| sys::rename_exclusive(&old_dir, old, &new_dir, new));
    match exclusive {
        Ok(()) => {
            // Some disks accept another case of the name, but keep the old one.
            if find_result_of_case_change(from, to) == Some(false) {
                return Err(Errno::NOSYS);
            }
            return Ok(Renamed::Done);
        }
        Err(Errno::EXIST) => return Ok(Renamed::Exists),
        Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP)
            if !is_dir || sys::RENAMES_OVER_FOLDERS => {}
        Err(e) => return Err(e),
    }

    if is_dir {
        // A plain rename can replace an empty folder only, so an own empty folder is a safe way.
        match sys::make_dir(&new_dir, new, true) {
            Ok(()) => {}
            Err(Errno::EXIST) => return Ok(Renamed::Exists),
            Err(e) => return Err(e),
        }
        if let Err(e) = sys::rename_over(&old_dir, old, &new_dir, new) {
            let _ = sys::remove_at(&new_dir, new, true);
            return Err(e);
        }
    } else {
        let link = probe
            .hit("rename.link", to)
            .and_then(|()| sys::hard_link(&old_dir, old, &new_dir, new));
        match link {
            Ok(()) => {
                sys::flush_dir(&new_dir)?;
                probe.hit("rename.linked", to)?;
                sys::remove_at(&old_dir, old, false)?;
            }
            Err(Errno::EXIST) => return Ok(Renamed::Exists),
            Err(Errno::PERM | Errno::OPNOTSUPP | Errno::NOSYS | Errno::MLINK | Errno::INVAL) => {
                if !reserve {
                    return Ok(Renamed::NoSafeWay);
                }
                match sys::create_file(&new_dir, new) {
                    Ok(_) => {}
                    Err(Errno::EXIST) => return Ok(Renamed::Exists),
                    Err(e) => return Err(e),
                }
                probe.hit("rename.reserved", to)?;
                if let Err(e) = sys::rename_over(&old_dir, old, &new_dir, new) {
                    let _ = sys::remove_at(&new_dir, new, false);
                    return Err(e);
                }
            }
            Err(e) => return Err(e),
        }
    }
    Ok(Renamed::Done)
}

pub(crate) fn flush_both_folders(new_dir: &Dir, old_dir: &Dir) -> Io<()> {
    sys::flush_dir(new_dir)?;
    sys::flush_dir(old_dir)
}

/// Removes one item that is not a folder, or one empty folder.
pub(crate) fn remove(path: &Path, is_dir: bool) -> Io<()> {
    let (dir, name) = open_parent(path)?;
    sys::remove_at(&dir, name, is_dir)?;
    sys::flush_dir(&dir)
}

/// Removes a temporary item that a job left behind.
pub(crate) fn remove_temporary(path: &Path) -> Io<()> {
    let (dir, name) = open_parent(path)?;
    sys::remove_temporary_at(&dir, name)?;
    sys::flush_dir(&dir)
}

/// After a rename that changes only the case, both paths lead to the item. The name in the folder
/// tells whether it happened. `None` if the paths are not such a pair.
pub(crate) fn find_result_of_case_change(from: &Path, to: &Path) -> Option<bool> {
    if !sys::is_case_change(from, to) {
        return None;
    }
    let (parent, name) = split_parent_and_name(to).ok()?;
    Some(sys::list_names(parent).ok()?.iter().any(|found| found == name))
}

/// `report.pdf` becomes `report (2).pdf`. Works on the units that the system counts (bytes, or
/// UTF-16 on Windows), and keeps the name within 255 of them after adding `reserve` more.
pub fn numbered(name: &OsStr, number: u32, is_dir: bool, reserve: usize) -> OsString {
    let text = |text: &str| sys::name_to_units(OsStr::new(text));
    let units = sys::name_to_units(name);
    let is_dot = |unit: &Unit| *unit == Unit::from(b'.');
    let mut cut = units.len();
    if !is_dir && let Some(dot) = units.iter().rposition(is_dot).filter(|dot| *dot > 0) {
        cut = dot;
        if units[..dot].ends_with(&text(".tar")) && dot > 4 {
            cut = dot - 4;
        }
    }
    let (mut stem, mut ending) = units.split_at(cut);
    if ending.len() > 64 {
        (stem, ending) = (&units, &[]);
    }
    let middle = if number < 2 { Vec::new() } else { text(&format!(" ({number})")) };
    let room = 255 - reserve - ending.len() - middle.len();
    if stem.len() > room {
        // Do not cut a character in half.
        let mut end = room;
        while end > 0 && sys::is_inside_character(stem[end]) {
            end -= 1;
        }
        stem = &stem[..end];
    }
    sys::units_to_name([stem, &middle, ending].concat())
}

/// The first free numbered name next to `path`.
pub(crate) fn free_name(path: &Path, is_dir: bool) -> Io<PathBuf> {
    let (parent, name) = split_parent_and_name(path)?;
    let dir = sys::open_dir(parent)?;
    for number in 2..u32::MAX {
        let candidate = numbered(name, number, is_dir, 0);
        if sys::read_ident_at(&dir, &candidate) == Err(Errno::NOENT) {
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
        let long = "ż".repeat(if cfg!(windows) { 250 } else { 125 }) + ".txt";
        let short = format_number(&long, false);
        let length = sys::name_to_units(OsStr::new(&short)).len();
        assert!(length <= 255 && short.ends_with(" (2).txt"));
    }
}
