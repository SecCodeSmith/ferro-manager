//! The trash on Windows: the Recycle Bin.
//!
//! Every drive has the folder `$Recycle.Bin` with one folder for each person. An item is there as
//! `$Rxxxxxx.txt`, and `$Ixxxxxx.txt` tells where it came from.

use std::ffi::{OsStr, OsString};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{Read, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use winsafe::{HPROCESS, TokenInfo, co};

use super::windows::{
    Errno, create_file, find_disk_root, flush, is_same_path, list_names, make_dir, open_dir,
    open_read, read_dir_ident, read_ident_at, remove_temporary_at, set_attributes,
};
use super::windows_path::to_normal;
use crate::error::Reason;
use crate::fsx::{self, Io, Probe};
use crate::trash::TrashEntry;

const BIN: &str = "$Recycle.Bin";
const HIDDEN_SYSTEM: u32 = 0x2 | 0x4;
/// This is how Explorer knows that a folder is a part of the Recycle Bin.
const DESKTOP_INI: &str = "[.ShellClassInfo]\r\n\
    CLSID={645FF040-5081-101B-9F08-00AA002F954E}\r\n\
    LocalizedResourceName=@%SystemRoot%\\system32\\shell32.dll,-8964\r\n";
/// The time of Windows counts 100 nanoseconds since 1601.
const TICKS_TO_1970: u64 = 116_444_736_000_000_000;

/// The Recycle Bin of one person on one drive.
#[derive(Debug, Clone)]
pub(crate) struct Trash {
    root: PathBuf,
}

/// The information file that belongs to an item in the bin.
fn info_path(stored: &Path) -> Option<PathBuf> {
    let name = stored.file_name()?.to_str()?;
    let rest = name.strip_prefix("$R")?;
    Some(stored.with_file_name(format!("$I{rest}")))
}

/// Finds the bin an item can be moved to without copying its content.
///
/// `home` is used in place of the bin of its own drive, if it is set.
pub(crate) fn find_trash(probe: &Probe, home: &Path, item: &Path) -> Result<Trash, Reason> {
    let missing = |_| Reason::TrashUnavailable;
    probe.hit("trash.find", item).map_err(missing)?;
    let parent = item.parent().ok_or(Reason::TrashUnavailable)?;
    let disk = read_dir_ident(&open_dir(parent)?)?.dev;
    if find_disk_of(home) == Some(disk) && fsx::make_dirs(home).is_ok() {
        return Ok(Trash { root: home.to_path_buf() });
    }
    find_bin(parent).map_err(missing)
}

fn find_disk_of(path: &Path) -> Option<u64> {
    let dir = path.ancestors().find_map(|folder| open_dir(folder).ok())?;
    Some(read_dir_ident(&dir).ok()?.dev)
}

/// The bin of the person on the disk of a folder. Removable and network drives have none.
fn find_bin(folder: &Path) -> Io<Trash> {
    let top = find_disk_root(folder)?;
    if winsafe::GetDriveType(Some(&top)) != co::DRIVE::FIXED {
        return Err(Errno::OPNOTSUPP);
    }
    // Only Windows creates the outer folder. With other permissions, one person could read what
    // another one removed, and Explorer calls the bin damaged.
    let bin = to_normal(Path::new(&top)).join(BIN);
    let dir = open_dir(&bin)?;
    let person = OsString::from(read_user_id()?);
    let root = bin.join(&person);
    if let Err(Errno::NOENT) = open_dir(&root) {
        create_own_folder(&root)?;
    }
    drop(dir);
    super::windows::check_writable(&root)?;
    Ok(Trash { root })
}

/// Creates the folder of the person as Explorer does. It gets its private permissions from the
/// folder around it.
fn create_own_folder(root: &Path) -> Io<()> {
    let (parent, name) = fsx::open_parent(root)?;
    make_dir(&parent, name, true)?;
    let dir = open_dir(root)?;
    write_new_file(root, OsStr::new("desktop.ini"), DESKTOP_INI.as_bytes())?;
    set_attributes(&dir.path_of(OsStr::new("desktop.ini"))?, HIDDEN_SYSTEM)?;
    set_attributes(&parent.path_of(name)?, HIDDEN_SYSTEM)
}

/// The number that Windows gives to the person, such as `S-1-5-21-…-1001`.
fn read_user_id() -> Io<String> {
    let token = HPROCESS::GetCurrentProcess().OpenProcessToken(co::TOKEN::QUERY)?;
    match token.GetTokenInformation(co::TOKEN_INFORMATION_CLASS::User)? {
        TokenInfo::User(user) => {
            let id = user.User.Sid().ok_or(Errno::OPNOTSUPP)?;
            Ok(winsafe::ConvertSidToStringSid(id)?)
        }
        _ => Err(Errno::OPNOTSUPP),
    }
}

/// Creates a file with its whole content, or nothing.
fn write_new_file(folder: &Path, name: &OsStr, content: &[u8]) -> Io<()> {
    let dir = open_dir(folder)?;
    let mut handle = create_file(&dir, name)?;
    let written = handle.file.write_all(content).map_err(Errno::from);
    let written = written.and_then(|()| flush(&handle));
    drop(handle);
    if written.is_err() {
        let _ = remove_temporary_at(&dir, name);
    }
    written
}

impl Trash {
    /// A free place for an item. The caller records it before `write_info` takes it. Names are
    /// random, as Explorer makes them, so the number only counts the attempts.
    pub fn free_place(&self, item: &Path, from: u32) -> Io<(PathBuf, u32)> {
        let dir = open_dir(&self.root)?;
        let is_free = |name: &str| read_ident_at(&dir, OsStr::new(name)) == Err(Errno::NOENT);
        for number in from..u32::MAX {
            let name = random_name() + &find_ending(item);
            if is_free(&format!("$R{name}")) && is_free(&format!("$I{name}")) {
                return Ok((self.root.join(format!("$R{name}")), number));
            }
        }
        Err(Errno::EXIST)
    }

    /// Creates the information file. `EXIST` means that another program was faster.
    pub fn write_info(&self, item: &Path, stored: &Path, _time: &str) -> Io<()> {
        let path = info_path(stored).ok_or(Errno::INVAL)?;
        let (folder, name) = fsx::split_parent_and_name(&path)?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() / 100);
        let time = u64::try_from(now).unwrap_or(0) + TICKS_TO_1970;
        write_new_file(folder, name, &encode_info(item, measure(item), time))
    }
}

/// The ending of a name with its dot. One that is not valid Unicode or very long is left out.
fn find_ending(item: &Path) -> String {
    let ending = item.extension().and_then(OsStr::to_str).filter(|ending| ending.len() < 64);
    ending.map(|ending| format!(".{ending}")).unwrap_or_default()
}

fn random_name() -> String {
    const SIGNS: &[u8; 36] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut random = RandomState::new().build_hasher().finish();
    let mut next = || {
        let sign = SIGNS[usize::try_from(random % 36).unwrap_or(0)];
        random /= 36;
        char::from(sign)
    };
    (0..6).map(|_| next()).collect()
}

/// The size of an item with everything in it. Explorer shows it and uses it for the size limit.
fn measure(path: &Path) -> u64 {
    let Ok(ident) = fsx::read_ident_of_path(path) else { return 0 };
    if !ident.is_dir() {
        return ident.size;
    }
    let names = list_names(path).unwrap_or_default();
    names.iter().map(|name| measure(&path.join(name))).sum()
}

/// The information file of Windows 10: version 2, size, time, length of the path, path.
fn encode_info(original: &Path, size: u64, time: u64) -> Vec<u8> {
    let mut path: Vec<u16> = to_normal(original).as_os_str().encode_wide().collect();
    path.push(0);
    let mut data = Vec::with_capacity(28 + path.len() * 2);
    data.extend(2u64.to_le_bytes());
    data.extend(size.to_le_bytes());
    data.extend(time.to_le_bytes());
    data.extend(u32::try_from(path.len()).unwrap_or(u32::MAX).to_le_bytes());
    data.extend(path.into_iter().flat_map(u16::to_le_bytes));
    data
}

/// Reads the original path and the time of the removal. Version 1 is from before Windows 10 and
/// has 260 places for the path, without a length.
fn decode_info(data: &[u8]) -> Option<(PathBuf, u64)> {
    let number = |at: usize| Some(u64::from_le_bytes(data.get(at..at + 8)?.try_into().ok()?));
    let path = match number(0)? {
        1 => data.get(24..)?,
        2 => data.get(28..)?,
        _ => return None,
    };
    let units = path.as_chunks().0.iter().map(|pair| u16::from_le_bytes(*pair));
    let units: Vec<u16> = units.take_while(|unit| *unit != 0).collect();
    Some((OsString::from_wide(&units).into(), number(16)?))
}

fn read_info(path: &Path) -> Option<(PathBuf, u64)> {
    let (dir, name) = fsx::open_parent(path).ok()?;
    let mut data = Vec::new();
    open_read(&dir, name).ok()?.file.take(1 << 17).read_to_end(&mut data).ok()?;
    decode_info(&data)
}

/// Removes the information file of `stored`, but only if it names `original`.
pub(crate) fn remove_info(stored: &Path, original: Option<&Path>) -> Io<()> {
    let path = info_path(stored).ok_or(Errno::INVAL)?;
    if let Some(original) = original
        && !read_info(&path).is_some_and(|(found, _)| is_same_path(&found, original))
    {
        return Ok(());
    }
    match fsx::remove(&path, false) {
        Err(Errno::NOENT) => Ok(()),
        other => other,
    }
}

/// Local time as `YYYY-MM-DDThh:mm:ss`.
fn format_time(time: u64) -> String {
    let local = winsafe::FileTimeToSystemTime(&time.into())
        .and_then(|utc| winsafe::SystemTimeToTzSpecificLocalTime(None, &utc));
    local.map_or_else(
        |_| String::new(),
        |t| {
            format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
                t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
            )
        },
    )
}

/// The items in the bins of all drives, and of each disk that holds one of `places`. Items that
/// other programs removed are there too.
pub(crate) fn list_entries(probe: &Probe, home: &Path, places: &[PathBuf]) -> Vec<TrashEntry> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut add = |root: PathBuf| {
        if roots.iter().all(|known| !is_same_path(known, &root)) {
            roots.push(root);
        }
    };
    if home.as_os_str().is_empty() {
        find_drives().iter().filter_map(|drive| find_bin(drive).ok()).for_each(|t| add(t.root));
    } else {
        add(home.to_path_buf());
    }
    for place in places {
        if let Ok(trash) = find_trash(probe, home, &place.join("item")) {
            add(trash.root);
        }
    }
    let mut entries: Vec<TrashEntry> = roots.iter().flat_map(|root| list_bin(root)).collect();
    entries.sort_by(|a, b| b.deleted.cmp(&a.deleted));
    entries
}

fn find_drives() -> Vec<PathBuf> {
    let drives = winsafe::GetLogicalDrives();
    (b'A'..=b'Z')
        .filter(|letter| drives & 1 << (letter - b'A') != 0)
        .map(|letter| format!("{}:\\", char::from(letter)).into())
        .collect()
}

fn list_bin(root: &Path) -> Vec<TrashEntry> {
    let names = list_names(root).unwrap_or_default().into_iter();
    names.filter_map(|name| read_entry(root.join(name))).collect()
}

fn read_entry(stored: PathBuf) -> Option<TrashEntry> {
    let (original, time) = read_info(&info_path(&stored)?)?;
    let kind = fsx::read_ident_of_path(&stored).ok()?.kind();
    // A stored path must not point outside with `..`.
    let is_plain = original.components().all(|part| part != Component::ParentDir);
    (original.is_absolute() && is_plain).then(|| TrashEntry {
        stored,
        original,
        deleted: format_time(time),
        kind,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn information_is_written_like_explorer_does() {
        let data = encode_info(Path::new(r"\\?\C:\a\ż.txt"), 5, 0x01D9_0000_0000_0000);
        let path: Vec<u8> = "C:\\a\\ż.txt\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(data[..8], [2, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(data[8..16], [5, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(data[16..24], [0, 0, 0, 0, 0, 0, 0xD9, 1]);
        assert_eq!(data[24..28], [11, 0, 0, 0]);
        assert_eq!(data[28..], path);
        assert_eq!(decode_info(&data), Some((r"C:\a\ż.txt".into(), 0x01D9_0000_0000_0000)));
    }

    #[test]
    fn information_of_older_windows_is_read() {
        let mut data = vec![0; 24 + 520];
        data[0] = 1;
        data[16] = 7;
        for (at, unit) in "D:\\old.txt".encode_utf16().enumerate() {
            data[24 + at * 2..26 + at * 2].copy_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(decode_info(&data), Some((r"D:\old.txt".into(), 7)));
        assert_eq!(decode_info(&data[..20]), None);
        assert_eq!(decode_info(&[3; 100]), None);
    }

    #[test]
    fn information_file_is_next_to_the_item() {
        let info = info_path(Path::new(r"C:\b\$RABC123.tar.gz")).expect("path");
        assert_eq!(info, Path::new(r"C:\b\$IABC123.tar.gz"));
        assert_eq!(info_path(Path::new(r"C:\b\desktop.ini")), None);
    }
}
