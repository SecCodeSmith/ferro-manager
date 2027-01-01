//! What a transfer needs from the two places that it connects.
//!
//! A transfer knows only the traits here. Another kind of place, such as a different protocol,
//! needs its own implementation and no change to the transfer.

mod local;
mod server;

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use ferro_core::{FileInfo, Reason};

pub(crate) use local::LocalStorage;
pub(crate) use server::ServerStorage;

/// Kind, size and time, and the permissions.
pub(crate) type Info = (FileInfo, u32);

/// What both ends can do.
pub(crate) trait Storage: Send {
    /// The connection broke, which stops the whole transfer.
    fn is_lost(&self) -> bool {
        false
    }

    /// Details of the item itself, or nothing if there is none. A link is not followed.
    fn read_info(&self, path: &Path) -> Result<Option<Info>, Reason>;

    /// The path of an item in a folder.
    fn join(&self, folder: &Path, name: &OsStr) -> PathBuf {
        folder.join(name)
    }

    /// The path of another item in the same folder.
    fn beside(&self, path: &Path, name: &OsStr) -> PathBuf {
        self.join(path.parent().unwrap_or(path), name)
    }
}

/// The end that files come from. Nothing here can change it.
pub(crate) trait SourceStorage: Storage {
    fn list_folder(&self, path: &Path) -> Result<Vec<(PathBuf, Info)>, Reason>;

    fn open_file(&self, path: &Path) -> Result<Box<dyn FileReader>, Reason>;
}

/// The end that files go to.
pub(crate) trait TargetStorage: Storage {
    /// Refuses a path that this place cannot have, or that would lead somewhere else.
    fn check_target(&self, _: &Path) -> Result<(), Reason> {
        Ok(())
    }

    /// The path as the place has it, if two different paths can lead to the same file there.
    fn find_stored_path(&self, _: &Path) -> Option<PathBuf> {
        None
    }

    /// Creates a new file that only its owner can read.
    fn create_file(&self, path: &Path) -> Result<Box<dyn FileWriter>, Reason>;

    /// Creates a folder that its owner can always use.
    fn create_folder(&self, path: &Path, mode: u32) -> Result<(), Reason>;

    /// Gives a finished file its final name. It never replaces another item.
    fn rename_without_replacing(&self, part: &Path, target: &Path) -> Result<(), Reason>;

    fn remove_file(&self, path: &Path) -> Result<(), Reason>;

    /// Removes an empty folder.
    fn remove_folder(&self, path: &Path) -> Result<(), Reason>;

    /// Makes sure that new names in a folder survive a power failure, if the place can do that.
    fn flush_folder(&self, path: &Path) -> Result<(), Reason>;

    /// Sets permissions and time. The content is what counts, so an error is not reported.
    fn apply_info(&self, path: &Path, info: &Info);
}

/// Puts the old file aside before the new one gets its name, so one of them always exists.
pub(crate) fn replace_in_steps(
    storage: &(impl TargetStorage + ?Sized),
    part: &Path,
    target: &Path,
    aside: &Path,
) -> Result<(), Reason> {
    storage.rename_without_replacing(target, aside)?;
    if let Err(reason) = storage.rename_without_replacing(part, target) {
        return match storage.rename_without_replacing(aside, target) {
            Ok(()) => Err(reason),
            Err(_) => Err(Reason::System(format!(
                "{reason}. The old file is now named {}",
                aside.display()
            ))),
        };
    }
    storage.remove_file(aside).map_err(|reason| {
        Reason::System(format!(
            "the new file is there, but the old one is left as {}: {reason}",
            aside.display()
        ))
    })
}

/// A similar path that nothing uses, such as `report (2).pdf`.
pub(crate) fn find_free_path(
    storage: &(impl Storage + ?Sized),
    target: &Path,
    is_folder: bool,
) -> Result<PathBuf, Reason> {
    let name = target.file_name().unwrap_or(OsStr::new("file"));
    for number in 2..10_000 {
        let path = storage.beside(target, &ferro_core::numbered(name, number, is_folder, 0));
        if storage.read_info(&path)?.is_none() {
            return Ok(path);
        }
    }
    Err(Reason::Exists)
}

/// An open file that is read from the beginning to the end.
pub(crate) trait FileReader {
    /// Returns the number of bytes, and 0 at the end.
    fn read_block(&mut self, buffer: &mut [u8]) -> Result<usize, Reason>;
}

/// A new file that is written from the beginning to the end.
pub(crate) trait FileWriter {
    fn write_block(&mut self, buffer: &[u8]) -> Result<(), Reason>;

    /// Makes sure that everything arrived.
    fn finish(self: Box<Self>) -> Result<(), Reason>;
}
