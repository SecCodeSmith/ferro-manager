//! What a transfer needs from the two places that it connects.
//!
//! A transfer knows only the traits here. Another kind of place, such as a different protocol,
//! needs its own implementation and no change to the transfer.

mod local;
mod server;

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
}

/// The end that files come from. Nothing here can change it.
pub(crate) trait SourceStorage: Storage {
    fn list_folder(&self, path: &Path) -> Result<Vec<(PathBuf, Info)>, Reason>;

    fn open_file(&self, path: &Path) -> Result<Box<dyn FileReader>, Reason>;
}

/// The end that files go to.
pub(crate) trait TargetStorage: Storage {
    /// Creates a new file that only its owner can read.
    fn create_file(&self, path: &Path) -> Result<Box<dyn FileWriter>, Reason>;

    /// Creates a folder that its owner can always use.
    fn create_folder(&self, path: &Path, mode: u32) -> Result<(), Reason>;

    /// Gives a finished file its final name. It never replaces another item.
    fn rename_without_replacing(&self, part: &Path, target: &Path) -> Result<(), Reason>;

    fn remove_file(&self, path: &Path) -> Result<(), Reason>;

    /// Sets permissions and time. The content is what counts, so an error is not reported.
    fn apply_info(&self, path: &Path, info: &Info);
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
