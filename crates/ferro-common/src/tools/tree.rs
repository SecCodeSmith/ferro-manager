//! Walking through folders here and on servers, without following links.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs::DirEntry;
use std::path::{Path, PathBuf};

use ferro_core::{Kind, Reason};
use ferro_remote::Place;

use super::Watch;
use crate::sys;

/// An item of a folder. Here its size is only read when it is needed.
pub(super) enum Item {
    /// On Windows it is large.
    Local(Box<DirEntry>),
    Server(ferro_remote::Item),
}

impl Item {
    pub fn name(&self) -> OsString {
        match self {
            Self::Local(entry) => entry.file_name(),
            Self::Server(item) => item.name.clone(),
        }
    }

    pub fn kind(&self) -> Kind {
        match self {
            Self::Local(entry) => match entry.file_type() {
                Ok(kind) if kind.is_file() => Kind::File,
                Ok(kind) if kind.is_dir() => Kind::Folder,
                Ok(kind) if kind.is_symlink() => Kind::Link,
                _ => Kind::Special,
            },
            Self::Server(item) => item.info.kind,
        }
    }

    /// The size, and what the other names of the same file have too.
    pub fn measure(&self) -> (u64, Option<(u64, u64)>) {
        match self {
            // The item can be gone already.
            Self::Local(entry) => {
                entry.metadata().map_or((0, None), |meta| (meta.len(), sys::read_hard_link(&meta)))
            }
            Self::Server(item) => (item.info.size, None),
        }
    }

    pub fn is_hidden(&self) -> bool {
        // Only Windows has a mark for it, and reads it together with the name.
        let is_marked = |entry: &DirEntry| {
            cfg!(windows) && entry.metadata().is_ok_and(|meta| sys::is_hidden(&meta))
        };
        self.name().as_encoded_bytes().starts_with(b".")
            || matches!(self, Self::Local(entry) if is_marked(entry))
    }
}

fn read_folder(place: &Place, folder: &Path) -> Result<Vec<Item>, Reason> {
    if let Some(server) = &place.server {
        return Ok(server.list_folder(folder)?.into_iter().map(Item::Server).collect());
    }
    let items = std::fs::read_dir(folder).and_then(|items| {
        items
            .map(|item| item.map(|item| Item::Local(Box::new(item))))
            .collect::<std::io::Result<_>>()
    });
    items.map_err(|e| Reason::System(e.to_string()))
}

/// Goes through folders, those near the start first.
pub(super) struct Walk<'a> {
    place: &'a Place,
    watch: &'a Watch,
    /// Folders that are left out.
    system: Vec<PathBuf>,
    waiting: VecDeque<PathBuf>,
    pub opened: usize,
    /// How many folders could not be opened.
    closed: usize,
}

impl<'a> Walk<'a> {
    /// The place is where the person started. It is not entered yet.
    pub fn new(place: &'a Place, watch: &'a Watch) -> Self {
        let mut system = Vec::new();
        if place.is_local() {
            system = sys::read_system_folders();
            system.retain(|folder| !place.path.starts_with(folder));
        }
        Self { place, watch, system, waiting: VecDeque::new(), opened: 0, closed: 0 }
    }

    /// Reads this folder later. Returns false for a folder of the system, which is left out.
    pub fn enter(&mut self, folder: PathBuf) -> bool {
        let enters = !self.system.contains(&folder);
        if enters {
            self.waiting.push_back(folder);
        }
        enters
    }

    /// The next folder and its items, or nothing at the end and after a stop.
    pub fn read_next(&mut self) -> Option<(PathBuf, Vec<Item>)> {
        while !self.watch.is_stopped() && !self.is_lost() {
            let folder = self.waiting.pop_front()?;
            match read_folder(self.place, &folder) {
                Ok(items) => {
                    self.opened += 1;
                    return Some((folder, items));
                }
                Err(_) if self.is_lost() => {}
                Err(_) => self.closed += 1,
            }
        }
        None
    }

    fn is_lost(&self) -> bool {
        self.place.server.as_ref().is_some_and(|server| server.is_lost())
    }

    /// The walk did not reach everything.
    pub fn is_cut_short(&self) -> bool {
        self.watch.is_stopped() || self.is_lost()
    }

    /// Sentences about what is missing, each with a space before it.
    pub fn describe_gaps(&self) -> String {
        let mut text = String::new();
        if self.is_lost() {
            text.push_str(" The connection was lost.");
        } else if self.watch.is_stopped() {
            text.push_str(" Stopped early.");
        }
        if self.closed > 0 {
            text.push_str(&format!(" {} could not be opened.", count(self.closed, "folder")));
        }
        text
    }
}

/// `1 folder` or `2 folders`.
pub(super) fn count(number: usize, word: &str) -> String {
    format!("{number} {word}{}", if number == 1 { "" } else { "s" })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Scenario: System folders in a search
    #[cfg(target_os = "linux")]
    #[test]
    fn system_folders() {
        let watch = Watch::default();
        let (root, proc) = (Place::local("/"), Place::local("/proc/self"));
        let mut walk = Walk::new(&root, &watch);
        assert!(walk.enter("/".into()) && walk.enter("/usr".into()));
        assert!(!walk.enter("/proc".into()));
        // Somebody who starts there wants to see it.
        assert!(Walk::new(&proc, &watch).enter("/proc".into()));
    }

    #[test]
    fn near_folders_first() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("a/b")).unwrap();
        std::fs::create_dir(dir.path().join("c")).unwrap();
        let (place, watch) = (Place::local(dir.path()), Watch::default());
        let mut walk = Walk::new(&place, &watch);
        walk.enter(place.path.clone());
        let mut depths = Vec::new();
        while let Some((folder, items)) = walk.read_next() {
            depths.push(folder.components().count() - place.path.components().count());
            items.iter().for_each(|item| assert!(walk.enter(folder.join(item.name()))));
        }
        assert_eq!(depths, [0, 1, 1, 2]);
    }
}
