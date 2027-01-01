//! Paths and names on Windows.
//!
//! The apps see normal paths such as `C:\Users\me`. Every step uses the verbatim form
//! `\\?\C:\Users\me`, because only that one has no limit of 260 characters and does not change
//! names such as `end.` or `CON`.

use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf, Prefix};

use super::{Errno, open_dir, read_ident_at};
use crate::fsx::{self, Io};

/// The start of a path: the drive or the shared folder, with its backslash.
fn verbatim_root(prefix: Prefix<'_>) -> Io<OsString> {
    let mut root = OsString::from(r"\\?\");
    match prefix {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            root.push(format!("{}:", char::from(letter.to_ascii_uppercase())));
        }
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
            root.push(r"UNC\");
            root.push(server);
            root.push(r"\");
            root.push(share);
        }
        Prefix::Verbatim(volume) => root.push(volume),
        // `\\.\` leads to devices.
        Prefix::DeviceNS(_) => return Err(Errno::INVAL),
    }
    root.push(r"\");
    Ok(root)
}

/// The drive of an absolute path in the verbatim form, and the names below it.
pub(super) fn split_root(path: &Path) -> Io<(PathBuf, Vec<&OsStr>)> {
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else { return Err(Errno::INVAL) };
    if !path.is_absolute() {
        return Err(Errno::INVAL);
    }
    let mut names = Vec::new();
    for part in parts {
        match part {
            Component::RootDir => {}
            Component::Normal(name) => names.push(name),
            _ => return Err(Errno::INVAL),
        }
    }
    Ok((verbatim_root(prefix.kind())?.into(), names))
}

pub(super) fn to_verbatim(path: &Path) -> Io<PathBuf> {
    let (mut verbatim, names) = split_root(path)?;
    for name in names {
        verbatim = add_name(&verbatim, name)?;
    }
    Ok(verbatim)
}

/// Adds one name to a verbatim path. `PathBuf::join` would read `a:b` as another drive, and
/// Windows would read it as a hidden part of the file `a`.
pub(super) fn add_name(folder: &Path, name: &OsStr) -> Io<PathBuf> {
    let is_separator = |unit: &u16| b"\\/:".map(u16::from).contains(unit);
    let units = name_to_units(name);
    let is_bad = units.is_empty() || units.len() > 255 || units.iter().any(is_separator);
    if is_bad || name == "." || name == ".." {
        return Err(Errno::BAD_NAME);
    }
    let mut path = folder.as_os_str().to_os_string();
    if !path.as_encoded_bytes().ends_with(b"\\") {
        path.push(r"\");
    }
    path.push(name);
    Ok(path.into())
}

/// The form for people, without `\\?\`.
pub(super) fn to_normal(path: &Path) -> PathBuf {
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else { return path.to_path_buf() };
    let mut normal = match prefix.kind() {
        Prefix::VerbatimDisk(letter) => OsString::from(format!("{}:", char::from(letter))),
        Prefix::VerbatimUNC(server, share) => {
            let mut root = OsString::from(r"\\");
            root.push(server);
            root.push(r"\");
            root.push(share);
            root
        }
        _ => return path.to_path_buf(),
    };
    normal.push(r"\");
    let names: Vec<&OsStr> = parts
        .filter_map(|part| if let Component::Normal(name) = part { Some(name) } else { None })
        .collect();
    normal.push(names.join(OsStr::new(r"\")));
    normal.into()
}

/// An absolute path. Like Windows, `..` is taken away in the text and does not look at links.
fn to_absolute(path: &Path) -> Io<PathBuf> {
    let whole = std::env::current_dir()?.join(path);
    // `C:name` starts at the current folder of that drive, which only Windows knows.
    let whole = if whole.is_absolute() { whole } else { std::path::absolute(path)? };
    let mut absolute = PathBuf::new();
    for part in whole.components() {
        match part {
            Component::ParentDir => {
                absolute.pop();
            }
            part => absolute.push(part),
        }
    }
    Ok(absolute)
}

/// The real path of a folder, without links.
pub(crate) fn find_real_folder(path: &Path) -> Io<PathBuf> {
    let asked = to_absolute(path)?;
    let verbatim = to_verbatim(&asked)?;
    let asked = to_normal(&verbatim);
    let real = match fs::canonicalize(&verbatim) {
        Ok(real) => to_normal(&real),
        Err(e) => {
            let e = Errno::from_io(&e);
            if matches!(e, Errno::NOENT | Errno::ACCESS) {
                return Err(e);
            }
            // Some virtual drives cannot tell real paths. Without a link, the path is real already.
            return open_dir(&asked).map(|_| asked);
        }
    };
    Ok(keep_drive_letter(&asked, &real).unwrap_or(real))
}

/// `\\server\share\a` becomes `Z:\a` again, if the person came through the network drive `Z:`.
fn keep_drive_letter(asked: &Path, real: &Path) -> Option<PathBuf> {
    let is_network = matches!(
        real.components().next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::UNC(..))
    );
    let drive = asked.ancestors().last()?;
    if !is_network || !matches!(drive.as_os_str().as_encoded_bytes(), [_, b':', b'\\']) {
        return None;
    }
    let shared = to_normal(&fs::canonicalize(to_verbatim(drive).ok()?).ok()?);
    Some(drive.join(real.strip_prefix(shared).ok()?))
}

/// The place for an item from the trash. Explorer writes the path as the person saw it, so it can
/// lead through a link.
pub(crate) fn find_place_to_restore(original: PathBuf) -> PathBuf {
    let place = original.parent().zip(original.file_name());
    let real = place.and_then(|(parent, name)| Some(find_real_folder(parent).ok()?.join(name)));
    real.unwrap_or(original)
}

// ----- Names -----

pub(crate) const BAD_NAME: &str = "it is empty, has one of \\ / : * ? \" < > |, ends with a dot or \
                                   a space, or is reserved for a device";

/// Whether an item can have this name and every program can use it.
pub(crate) fn is_possible_name(name: &OsStr) -> bool {
    let units: Vec<u16> = name.encode_wide().collect();
    let is_bad = |unit: &u16| *unit < 32 || br#"\/:*?"<>|"#.map(u16::from).contains(unit);
    let has_bad_end = units.last().is_none_or(|unit| b". ".map(u16::from).contains(unit));
    !has_bad_end && !units.iter().any(is_bad) && !is_device_name(name)
}

/// `CON`, `nul.txt` and others mean a device in every folder.
fn is_device_name(name: &OsStr) -> bool {
    let name = name.to_string_lossy().to_uppercase();
    let stem = name.split('.').next().unwrap_or_default().trim_end_matches(' ');
    let is_numbered = |kind: &str| {
        let number = stem.strip_prefix(kind).unwrap_or_default();
        let mut digits = number.chars();
        matches!((digits.next(), digits.next()), (Some('1'..='9' | '¹' | '²' | '³'), None))
    };
    ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem)
        || is_numbered("COM")
        || is_numbered("LPT")
}

/// What the length of a name is counted in.
pub(crate) type Unit = u16;

pub(crate) fn name_to_units(name: &OsStr) -> Vec<Unit> {
    name.encode_wide().collect()
}

pub(crate) fn units_to_name(units: Vec<Unit>) -> OsString {
    OsString::from_wide(&units)
}

/// Whether a name cut before this unit would have half a character at its end.
pub(crate) fn is_inside_character(unit: Unit) -> bool {
    (0xDC00..0xE000).contains(&unit)
}

// ----- Comparing -----

/// Windows compares names unit by unit in upper case. Characters that become longer stay.
pub(crate) fn fold_name(text: &OsStr) -> Vec<Unit> {
    let fold = |unit: u16| {
        let upper = char::from_u32(unit.into()).map(char::to_uppercase);
        match upper.map(|mut upper| (upper.next(), upper.next())) {
            Some((Some(upper), None)) => u16::try_from(u32::from(upper)).unwrap_or(unit),
            _ => unit,
        }
    };
    text.encode_wide().map(fold).collect()
}

fn fold_path(path: &Path) -> Vec<Vec<u16>> {
    let path = to_verbatim(path).unwrap_or_else(|_| path.to_path_buf());
    path.components().map(|part| fold_name(part.as_os_str())).collect()
}

/// Whether two paths are equal for this system. Links are not looked at.
pub(crate) fn is_same_path(a: &Path, b: &Path) -> bool {
    fold_path(a) == fold_path(b)
}

/// Whether `path` is `folder` or below it.
pub(crate) fn is_at_or_below(path: &Path, folder: &Path) -> bool {
    fold_path(path).starts_with(&fold_path(folder))
}

/// Whether both paths are one item and only the case of its name differs. A folder can also be
/// set to tell them apart, so the items are compared too.
pub(crate) fn is_case_change(from: &Path, to: &Path) -> bool {
    if from.file_name() == to.file_name() || !is_same_path(from, to) {
        return false;
    }
    let Ok((dir, old)) = fsx::open_parent(from) else { return false };
    let Some(new) = to.file_name() else { return false };
    match (read_ident_at(&dir, old), read_ident_at(&dir, new)) {
        // Some network drives have no item numbers, so the details have to be enough.
        (Ok(old), Ok(new)) if old.ino == 0 => old == new,
        (Ok(old), Ok(new)) => old.same_object(&new),
        _ => false,
    }
}

// ----- The journal -----

/// UTF-16 in little endian. It keeps every path, also one that is not valid Unicode.
pub(crate) fn path_to_blob(path: &Path) -> Cow<'_, [u8]> {
    path.as_os_str().encode_wide().flat_map(u16::to_le_bytes).collect::<Vec<u8>>().into()
}

pub(crate) fn blob_to_path(bytes: Vec<u8>) -> PathBuf {
    let units: Vec<u16> =
        bytes.as_chunks().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    OsString::from_wide(&units).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verbatim(path: &str) -> String {
        let verbatim = to_verbatim(Path::new(path)).expect(path);
        assert_eq!(to_verbatim(&to_normal(&verbatim)), Ok(verbatim.clone()), "{path}");
        verbatim.into_os_string().into_string().expect("text")
    }

    #[test]
    fn paths_become_verbatim_and_normal_again() {
        assert_eq!(verbatim(r"c:\a\b."), r"\\?\C:\a\b.");
        assert_eq!(verbatim(r"C:/a/CON"), r"\\?\C:\a\CON");
        assert_eq!(verbatim(r"C:\"), r"\\?\C:\");
        assert_eq!(verbatim(r"\\server\share\a"), r"\\?\UNC\server\share\a");
        assert_eq!(verbatim(r"\\?\UNC\server\share\a"), r"\\?\UNC\server\share\a");
        for bad in [r"a\b", r"C:a", r"\a", r"\\.\PhysicalDrive0", r"C:\a\..\b", r"C:\a:b"] {
            assert!(to_verbatim(Path::new(bad)).is_err(), "{bad}");
        }
        assert_eq!(to_normal(Path::new(r"\\?\UNC\server\share\a")), Path::new(r"\\server\share\a"));
    }

    #[test]
    fn a_name_cannot_leave_its_folder() {
        for bad in ["", ".", "..", r"a\b", "a/b", "a:b", "D:"] {
            assert_eq!(add_name(Path::new(r"\\?\C:\a"), OsStr::new(bad)), Err(Errno::BAD_NAME));
        }
    }

    #[test]
    fn names_that_windows_cannot_store() {
        let bad = [
            "",
            ".",
            "..",
            "a/b",
            r"a\b",
            "a:b",
            "a*",
            "a?",
            "a\"b",
            "<a",
            "a>",
            "a|b",
            "a\n",
            "end.",
            "end ",
            "con",
            "NUL",
            "nul.txt",
            "Com1",
            "LPT9.tar.gz",
            "COM¹",
            "aux .c",
            "conin$",
        ];
        for name in bad {
            assert!(!is_possible_name(OsStr::new(name)), "{name:?}");
        }
        for name in ["a", ".a", "a.b", "console", "COM", "COM0", "COM10", "nul1", "ż", "a b"] {
            assert!(is_possible_name(OsStr::new(name)), "{name:?}");
        }
    }

    #[test]
    fn case_does_not_matter_in_paths() {
        let (a, b) = (Path::new(r"c:\Dir\ŻÓŁW.txt"), Path::new(r"\\?\C:\dIR\żółw.TXT"));
        assert!(is_same_path(a, b));
        assert!(is_at_or_below(a, Path::new(r"C:\DIR")));
        assert!(!is_at_or_below(a, Path::new(r"C:\DI")));
    }

    #[test]
    fn stored_paths_keep_every_unit() {
        let name = OsString::from_wide(&[0x43, 0x3A, 0x5C, 0xD800, 0x61, 0xDC00, 0x17C]);
        let path = PathBuf::from(name);
        assert_eq!(blob_to_path(path_to_blob(&path).into_owned()), path);
    }
}
