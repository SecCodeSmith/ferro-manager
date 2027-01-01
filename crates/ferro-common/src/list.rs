//! Reading a folder on this computer or on a server.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ferro_core::{Kind, Reason};
use ferro_remote::{Connection, Place};

use crate::pattern::Pattern;
use crate::tools::archive;

/// One row.
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: OsString,
    pub shown: String,
    pub folder: bool,
    pub link: Option<PathBuf>,
    /// 0 for folders that were not counted.
    pub size: u64,
    pub modified: Option<SystemTime>,
    /// The size of this folder was counted.
    pub counted: bool,
}

impl Entry {
    /// Files always have a size, and folders after they were counted.
    pub fn has_size(&self) -> bool {
        !self.folder || self.counted
    }

    /// Whether a panel with this filter shows it. Folders are the way to other files.
    pub fn fits(&self, filter: &Pattern) -> bool {
        self.folder || filter.is_empty() || filter.fits(&self.shown)
    }
}

pub struct Content {
    pub entries: Vec<Entry>,
    pub free: Option<u64>,
}

/// Why a folder is not shown, in words for people.
pub type Shown = Result<Content, String>;

pub fn read_folder(place: &Place, hidden: bool) -> Shown {
    match &place.server {
        Some(server) => read_server(server, &place.path, hidden),
        None if archive::leads_out(&place.path) => Err(archive::LEADS_OUT.into()),
        None => read_local(&place.path, hidden).map_err(|e| match e.kind() {
            std::io::ErrorKind::PermissionDenied => NO_PERMISSION.to_string(),
            std::io::ErrorKind::NotFound => NOT_THERE.to_string(),
            std::io::ErrorKind::NotADirectory => "This is not a folder.".to_string(),
            _ => format!("This folder cannot be opened: {e}"),
        }),
    }
}

const NO_PERMISSION: &str = "You have no permission to open this folder.";
const NOT_THERE: &str = "This folder does not exist.";

fn read_server(server: &Connection, path: &Path, hidden: bool) -> Shown {
    let items = server.list_folder(path).map_err(|reason| match reason {
        _ if server.is_lost() => "The connection was lost. Press F9 and open it again.".to_string(),
        Reason::Permission => NO_PERMISSION.to_string(),
        Reason::NotFound => NOT_THERE.to_string(),
        reason => format!("This folder cannot be opened: {reason}"),
    })?;
    let shown =
        items.into_iter().filter(|i| hidden || !i.name.as_encoded_bytes().starts_with(b"."));
    let entries = shown.map(|item| Entry {
        shown: item.name.to_string_lossy().into_owned(),
        name: item.name,
        folder: item.folder,
        link: item.link.filter(|_| item.info.kind == Kind::Link),
        size: if item.folder { 0 } else { item.info.size },
        modified: Some(item.info.modified),
        counted: false,
    });
    Ok(Content { entries: entries.collect(), free: None })
}

fn read_local(path: &Path, hidden: bool) -> std::io::Result<Content> {
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        let name = entry.file_name();
        if !hidden && name.as_encoded_bytes().starts_with(b".") {
            continue;
        }
        // The item can be gone already. Then it is simply not shown.
        let Ok(meta) = entry.metadata() else { continue };
        if !hidden && crate::sys::is_hidden(&meta) {
            continue;
        }
        let link = meta.is_symlink().then(|| std::fs::read_link(entry.path()).unwrap_or_default());
        let folder = meta.is_dir() || (link.is_some() && entry.path().is_dir());
        entries.push(Entry {
            shown: name.to_string_lossy().into_owned(),
            name,
            folder,
            link,
            size: if folder { 0 } else { meta.len() },
            modified: meta.modified().ok(),
            counted: false,
        });
    }
    Ok(Content { entries, free: crate::sys::read_free_space(path) })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Scenario: Hidden files
    #[test]
    fn hidden_files() {
        let dir = tempfile::tempdir().unwrap();
        for name in [".a", "b", "c"] {
            std::fs::write(dir.path().join(name), "").unwrap();
        }
        let read = |hidden| {
            let content = read_local(dir.path(), hidden).unwrap();
            assert!(content.free.is_some_and(|free| free > 0));
            let mut names: Vec<_> = content.entries.into_iter().map(|entry| entry.shown).collect();
            names.sort();
            names
        };
        #[cfg(windows)]
        {
            let path = dir.path().join("c");
            let hidden = winsafe::co::FILE_ATTRIBUTE::HIDDEN;
            winsafe::SetFileAttributes(path.to_str().unwrap(), hidden).unwrap();
            assert_eq!(read(false), ["b"]);
        }
        #[cfg(unix)]
        assert_eq!(read(false), ["b", "c"]);
        assert_eq!(read(true), [".a", "b", "c"]);
    }
}
