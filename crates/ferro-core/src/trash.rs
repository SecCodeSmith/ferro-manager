//! The trash of the freedesktop.org Trash specification 1.0.

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, FileType, Mode, OFlags, fsync, mkdirat, openat, statat, unlinkat};
use rustix::io::Errno;
use rustix::process::geteuid;

use crate::copy::write_all;
use crate::error::Reason;
use crate::fsx::{self, Io, Kind, Probe};

const INFO_ENDING: &str = ".trashinfo";

/// One trash folder.
#[derive(Debug, Clone)]
pub(crate) struct Trash {
    root: PathBuf,
    /// Set for the trash of a mounted disk: paths are stored relative to this folder.
    top: Option<PathBuf>,
}

/// An item in the trash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashEntry {
    /// Where the item is now.
    pub stored: PathBuf,
    /// Where it was before.
    pub original: PathBuf,
    /// Local time of the deletion, as `YYYY-MM-DDThh:mm:ss`.
    pub deleted: String,
    /// What it is.
    pub kind: Kind,
}

/// The information file that belongs to an item in the trash.
pub(crate) fn info_path(stored: &Path) -> Option<PathBuf> {
    let mut name = stored.file_name()?.to_os_string();
    name.push(INFO_ENDING);
    Some(stored.parent()?.parent()?.join("info").join(name))
}

/// Finds the trash an item can be moved to without copying its content.
pub(crate) fn find_trash(probe: &Probe, home: &Path, item: &Path) -> Result<Trash, Reason> {
    let missing = |_| Reason::TrashUnavailable;
    probe.hit("trash.find", item).map_err(missing)?;
    let parent = item.parent().ok_or(Reason::TrashUnavailable)?;
    let device = fsx::read_ident_of_path(parent)?.dev;

    if nearest_device(home) == Some(device) && fsx::make_dirs(home).is_ok() {
        let trash = Trash { root: home.to_path_buf(), top: None };
        if trash.prepare().is_ok() {
            return Ok(trash);
        }
    }

    let mut top = parent;
    while let Some(up) = top.parent() {
        if fsx::read_ident_of_path(up).or_else(|_| root_ident(up)).map(|i| i.dev) != Ok(device) {
            break;
        }
        top = up;
    }
    disk_trash(top).map_err(missing)
}

fn root_ident(path: &Path) -> Io<fsx::Ident> {
    fsx::read_ident(fsx::open_dir(path)?)
}

fn nearest_device(path: &Path) -> Option<u64> {
    path.ancestors().find_map(|p| root_ident(p).ok()).map(|i| i.dev)
}

fn disk_trash(top: &Path) -> Io<Trash> {
    let user = geteuid().as_raw();
    let dir = fsx::open_dir(top)?;
    let shared = statat(&dir, ".Trash", AtFlags::SYMLINK_NOFOLLOW).is_ok_and(|stat| {
        FileType::from_raw_mode(stat.st_mode) == FileType::Directory && stat.st_mode & 0o1000 != 0
    });
    if shared && let Ok(trash) = own_trash(top, top.join(".Trash").join(user.to_string())) {
        return Ok(trash);
    }
    own_trash(top, top.join(format!(".Trash-{user}")))
}

fn own_trash(top: &Path, root: PathBuf) -> Io<Trash> {
    let (parent, name) = fsx::open_parent(&root)?;
    match mkdirat(&parent, name, Mode::RWXU) {
        Ok(()) | Err(Errno::EXIST) => {}
        Err(e) => return Err(e),
    }
    // `open_dir` refuses a symbolic link; the owner check refuses a folder set as a trap.
    let stat = rustix::fs::fstat(fsx::open_dir(&root)?)?;
    if stat.st_uid != geteuid().as_raw() {
        return Err(Errno::PERM);
    }
    let trash = Trash { root, top: Some(top.to_path_buf()) };
    trash.prepare()?;
    Ok(trash)
}

impl Trash {
    fn prepare(&self) -> Io<()> {
        let dir = fsx::open_dir(&self.root)?;
        for name in ["files", "info"] {
            match mkdirat(&dir, name, Mode::RWXU) {
                Ok(()) | Err(Errno::EXIST) => {}
                Err(e) => return Err(e),
            }
            rustix::fs::accessat(
                fsx::open_dir(&self.root.join(name))?,
                ".",
                rustix::fs::Access::WRITE_OK | rustix::fs::Access::EXEC_OK,
                AtFlags::EACCESS,
            )?;
        }
        Ok(())
    }

    /// A free place for an item, starting with number `from`. The caller records it before
    /// `write_info` takes it.
    pub fn free_place(&self, item: &Path, from: u32) -> Io<(PathBuf, u32)> {
        let (_, name) = fsx::split_parent_and_name(item)?;
        let files = fsx::open_dir(&self.root.join("files"))?;
        let info = fsx::open_dir(&self.root.join("info"))?;
        for number in from..u32::MAX {
            let name = fsx::numbered(name, number, false, INFO_ENDING.len());
            let mut info_name = name.clone();
            info_name.push(INFO_ENDING);
            if fsx::read_ident_at(&files, &name) == Err(Errno::NOENT)
                && fsx::read_ident_at(&info, &info_name) == Err(Errno::NOENT)
            {
                return Ok((self.root.join("files").join(name), number));
            }
        }
        Err(Errno::EXIST)
    }

    /// Creates the information file. `EXIST` means that another program was faster.
    pub fn write_info(&self, item: &Path, stored: &Path, time: &str) -> Io<()> {
        let path = info_path(stored).ok_or(Errno::INVAL)?;
        let (dir, name) = fsx::open_parent(&path)?;
        let flags = OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC;
        let file = openat(&dir, name, flags, Mode::RUSR | Mode::WUSR)?;
        let shown = self.top.as_ref().and_then(|top| item.strip_prefix(top).ok()).unwrap_or(item);
        let text = format!("[Trash Info]\nPath={}\nDeletionDate={time}\n", encode_path(shown));
        let written = write_all(&file, text.as_bytes(), 0).and_then(|()| fsync(&file));
        if let Err(e) = written {
            let _ = unlinkat(&dir, name, AtFlags::empty());
            return Err(e);
        }
        fsx::flush_dir(dir)
    }
}

/// Removes the information file of `stored`, but only if it names `original`.
pub(crate) fn remove_info(stored: &Path, original: Option<&Path>) -> Io<()> {
    let path = info_path(stored).ok_or(Errno::INVAL)?;
    if let Some(original) = original {
        match read_info(&path) {
            Some((found, _)) if original.ends_with(&found) || found == original => {}
            _ => return Ok(()),
        }
    }
    match fsx::remove(&path, false) {
        Err(Errno::NOENT) => Ok(()),
        other => other,
    }
}

fn read_info(path: &Path) -> Option<(PathBuf, String)> {
    let (dir, name) = fsx::open_parent(path).ok()?;
    let file = std::fs::File::from(fsx::open_read(dir, name).ok()?);
    let mut text = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(file, 1 << 16), &mut text).ok()?;
    let field = |key: &[u8]| {
        text.split(|b| *b == b'\n').find_map(|line| line.strip_prefix(key)).map(<[u8]>::to_vec)
    };
    let original = PathBuf::from(decode_path(&field(b"Path=")?));
    let deleted = field(b"DeletionDate=").unwrap_or_default();
    Some((original, String::from_utf8_lossy(&deleted).into_owned()))
}

/// The items in the home trash and in the trash of each disk that holds one of `places`.
pub(crate) fn list_entries(probe: &Probe, home: &Path, places: &[PathBuf]) -> Vec<TrashEntry> {
    let mut trashes = vec![Trash { root: home.to_path_buf(), top: None }];
    for place in places {
        if let Ok(trash) = find_trash(probe, home, &place.join("item"))
            && trashes.iter().all(|t| t.root != trash.root)
        {
            trashes.push(trash);
        }
    }
    let mut entries = Vec::new();
    for trash in trashes {
        for name in fsx::list_names(&trash.root.join("files")).unwrap_or_default() {
            let stored = trash.root.join("files").join(name);
            let info = info_path(&stored).and_then(|path| read_info(&path));
            let (Some((original, deleted)), Ok(ident)) = (info, fsx::read_ident_of_path(&stored))
            else {
                continue;
            };
            let original = match &trash.top {
                Some(top) => top.join(original),
                None => original,
            };
            // A stored path must not point outside with `..`.
            let plain = original.components().all(|c| c != std::path::Component::ParentDir);
            if original.is_absolute() && plain {
                entries.push(TrashEntry { stored, original, deleted, kind: ident.kind() });
            }
        }
    }
    entries.sort_by(|a, b| b.deleted.cmp(&a.deleted));
    entries
}

fn encode_path(path: &Path) -> String {
    let mut text = String::new();
    for byte in path.as_os_str().as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                text.push(char::from(*byte));
            }
            other => text.push_str(&format!("%{other:02X}")),
        }
    }
    text
}

fn decode_path(text: &[u8]) -> OsString {
    let mut bytes = Vec::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        let hex = text.get(at + 1..at + 3).and_then(|h| std::str::from_utf8(h).ok());
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(byte) if text[at] == b'%' => {
                bytes.push(byte);
                at += 3;
            }
            _ => {
                bytes.push(text[at]);
                at += 1;
            }
        }
    }
    OsString::from_vec(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_paths_keep_every_byte() {
        let path = PathBuf::from(OsString::from_vec(b"/a b/100%/\xff\n\xc5\xbc.txt".to_vec()));
        let text = encode_path(&path);
        assert_eq!(text, "/a%20b/100%25/%FF%0A%C5%BC.txt");
        assert_eq!(decode_path(text.as_bytes()), path);
    }

    #[test]
    fn information_file_is_next_to_the_files_folder() {
        let info = info_path(Path::new("/t/files/a.txt")).expect("path");
        assert_eq!(info, Path::new("/t/info/a.txt.trashinfo"));
    }
}
