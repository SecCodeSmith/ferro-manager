//! Looking into a file, and finding the programs for it.

use std::io::Read;
use std::path::{Path, PathBuf};

use ferro_remote::Place;

use crate::ask::{COPY_TO_OPEN, ONE_ITEM};
use crate::format;

/// More would make the window slow.
const LIMIT: usize = 1 << 20;
/// Longer lines are broken for the same reason.
const LONGEST_LINE: usize = 2000;

const VIEWERS: &[&str] = &["less", "more"];
const EDITORS: &[&str] = &["editor", "nano", "vim", "vi"];

/// The beginning of a text file.
#[derive(Debug, PartialEq, Eq)]
pub struct Beginning {
    pub text: String,
    /// Whether the file has more.
    pub has_more: bool,
}

/// The only selected item, or what to tell the person.
pub fn choose_one(selected: Vec<PathBuf>) -> Result<PathBuf, String> {
    <[PathBuf; 1]>::try_from(selected).map(|[path]| path).map_err(|_| ONE_ITEM.into())
}

/// The selected file, if it can be viewed and edited. A pipe would block for ever.
pub fn choose_file(place: &Place, selected: Vec<PathBuf>) -> Result<PathBuf, String> {
    let path = choose_one(selected)?;
    if !place.is_local() {
        return Err(COPY_TO_OPEN.into());
    }
    let name = format::name(&path);
    match std::fs::metadata(&path) {
        Ok(meta) if meta.is_file() => Ok(path),
        Ok(meta) if meta.is_dir() => Err(format!("{name} is a folder. Enter opens it.")),
        Ok(_) => Err(format!("{name} is a special file and cannot be shown.")),
        Err(e) => Err(format!("{name} cannot be opened: {e}")),
    }
}

pub fn read_beginning(path: &Path) -> Result<Beginning, String> {
    read_up_to(path, LIMIT)
}

fn read_up_to(path: &Path, limit: usize) -> Result<Beginning, String> {
    let name = format::name(path);
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path);
    file.and_then(|file| file.take(limit as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("{name} cannot be read: {e}"))?;
    if bytes.contains(&0) {
        return Err(format!("{name} is not a text. Enter opens it with its program."));
    }
    let has_more = bytes.len() > limit;
    bytes.truncate(limit);
    if has_more {
        // The last letter may be cut in half.
        let cut = std::str::from_utf8(&bytes).err().filter(|e| e.error_len().is_none());
        bytes.truncate(cut.map_or(limit, |e| e.valid_up_to()));
    }
    Ok(Beginning { text: break_long_lines(&String::from_utf8_lossy(&bytes)), has_more })
}

fn break_long_lines(text: &str) -> String {
    let (mut broken, mut length) = (String::with_capacity(text.len()), 0);
    for letter in text.chars() {
        length = if letter == '\n' { 0 } else { length + 1 };
        if length > LONGEST_LINE {
            broken.push('\n');
            length = 1;
        }
        broken.push(letter);
    }
    broken
}

/// The command that shows a file in the terminal.
pub fn find_viewer() -> Option<String> {
    find_program(&["PAGER"], VIEWERS, read_variable, is_installed)
}

/// The command that edits a file in the terminal.
pub fn find_editor() -> Option<String> {
    find_program(&["VISUAL", "EDITOR"], EDITORS, read_variable, is_installed)
}

/// What the person chose, or else the first program that is there.
fn find_program(
    variables: &[&str],
    programs: &[&str],
    read: impl Fn(&str) -> Option<String>,
    is_there: impl Fn(&str) -> bool,
) -> Option<String> {
    let chosen = variables.iter().filter_map(|name| read(name)).find(|v| !v.trim().is_empty());
    chosen.or_else(|| programs.iter().find(|name| is_there(name)).map(ToString::to_string))
}

fn read_variable(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn is_installed(program: &str) -> bool {
    let folders = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&folders).any(|folder| folder.join(program).is_file())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Scenario: Large text
    #[test]
    fn large_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        std::fs::write(&path, "one\ntwö").unwrap();
        let read = |limit| {
            let beginning = read_up_to(&path, limit).unwrap();
            (beginning.text, beginning.has_more)
        };
        assert_eq!(read(100), ("one\ntwö".into(), false));
        assert_eq!(read(8), ("one\ntwö".into(), false));
        assert_eq!(read(7), ("one\ntw".into(), true));
        std::fs::write(&path, "x".repeat(LONGEST_LINE * 2 + 1)).unwrap();
        let lengths: Vec<_> = read(100_000).0.lines().map(str::len).collect();
        assert_eq!(lengths, [LONGEST_LINE, LONGEST_LINE, 1]);
    }

    /// Scenario: Not a text
    /// Scenario: Not a file
    #[test]
    fn other_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        std::fs::write(&path, b"\x89PNG\0\0").unwrap();
        assert!(read_beginning(&path).unwrap_err().contains("a.png is not a text"));
        let here = Place::local(dir.path());
        let choose = |paths: Vec<PathBuf>| choose_file(&here, paths);
        assert_eq!(choose(vec![path.clone()]), Ok(path.clone()));
        assert!(choose(vec![dir.path().into()]).unwrap_err().contains("is a folder"));
        assert!(choose(vec!["/dev/null".into()]).unwrap_err().contains("special file"));
        assert!(choose(vec![dir.path().join("gone")]).is_err());
        assert_eq!(choose(vec![path.clone(), path]), Err(ONE_ITEM.into()));
        assert_eq!(choose(vec![]), Err(ONE_ITEM.into()));
    }

    /// Scenario: View in the terminal
    /// Scenario: Edit in the terminal
    #[test]
    fn programs() {
        let find = |set: &[(&str, &str)], installed: &[&str]| {
            let read = |name: &str| {
                set.iter().find(|(other, _)| *other == name).map(|(_, value)| value.to_string())
            };
            find_program(&["VISUAL", "EDITOR"], EDITORS, read, |name| installed.contains(&name))
        };
        assert_eq!(find(&[("EDITOR", "ed"), ("VISUAL", "code -w")], &[]).unwrap(), "code -w");
        assert_eq!(find(&[("EDITOR", "ed"), ("VISUAL", " ")], &["vi"]).unwrap(), "ed");
        assert_eq!(find(&[], &["vi", "nano"]).unwrap(), "nano");
        assert_eq!(find(&[], &[]), None);
    }
}
