//! Errors of whole jobs, and reasons why a single item was not processed.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::sys::{self, Errno};

/// Something that stops a whole request or job.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// The journal could not be opened, read or written.
    #[error("the job journal cannot be used: {0}")]
    Journal(String),
    /// A path has no usable file name, or does not exist.
    #[error("{path}: {reason}", path = .path.display())]
    Path {
        /// The path the caller gave.
        path: PathBuf,
        /// Why it cannot be used.
        reason: Reason,
    },
    /// The target folder cannot be written.
    #[error("{}: you have no permission to write in this folder", .0.display())]
    TargetNotWritable(PathBuf),
    /// The target is not a folder.
    #[error("{}: not a folder", .0.display())]
    TargetNotFolder(PathBuf),
    /// A name that no file can have.
    #[error("“{}” cannot be a name: {}", .0.display(), sys::BAD_NAME)]
    BadName(OsString),
    /// The new name belongs to another item.
    #[error("the name “{}” is already in use here", .0.display())]
    NameInUse(OsString),
    /// Two items would get this name.
    #[error("two items would get the name “{}”", .0.display())]
    SameNewName(OsString),
    /// Items would take their names from each other.
    #[error(
        "“{}” and another item would swap their names, so give them other names first", .0.display()
    )]
    NamesInCircle(OsString),
    /// An item would be copied or moved onto itself.
    #[error("{}: source and target are the same item", .0.display())]
    SameItem(PathBuf),
    /// A folder would be copied or moved into itself.
    #[error("{}: a folder cannot be placed inside itself", .0.display())]
    IntoItself(PathBuf),
    /// Permanent delete was started without a matching confirmation.
    #[error("permanent delete of {expected} items needs a confirmation of that number")]
    ConfirmationNeeded {
        /// The number of items the confirmation must state.
        expected: usize,
    },
    /// The items on disk no longer match the confirmed number.
    #[error("the folder changed: {confirmed} items were confirmed, but {found} are there now")]
    ConfirmationOutdated {
        /// The confirmed number.
        confirmed: usize,
        /// The number found just before deleting.
        found: usize,
    },
    /// No job with this number can be undone or continued.
    #[error("this job cannot be undone or continued")]
    NoSuchJob,
    /// The job belongs to another running process.
    #[error("this job is in use by another Ferro window")]
    JobInUse,
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::Journal(error.to_string())
    }
}

/// Why one item was skipped or failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Reason {
    /// The caller chose to skip it.
    #[error("skipped by choice")]
    Chosen,
    /// The job was cancelled before this item was finished.
    #[error("the job was cancelled")]
    Cancelled,
    /// The item is not the one that was planned, or it changed during the step.
    #[error("the item changed after the job was planned")]
    Changed,
    /// Another item already uses the target path.
    #[error("another item already uses this path")]
    Exists,
    /// The item does not exist.
    #[error("the item does not exist")]
    NotFound,
    /// Permission was denied.
    #[error("permission denied")]
    Permission,
    /// There is no usable trash for this file system.
    #[error("trash is not available for this item")]
    TrashUnavailable,
    /// Devices, sockets and named pipes are not copied.
    #[error("special files are not copied")]
    Special,
    /// The folder that contains the item was not processed.
    #[error("its folder was not processed")]
    Parent,
    /// The folder still contains items, so it was kept.
    #[error("the folder still contains items and was kept")]
    NotEmpty,
    /// The copy did not match the source.
    #[error("the copy differs from the source")]
    Checksum,
    /// A symbolic link took the place of a folder.
    #[error("a folder on the way was replaced by a symbolic link")]
    Redirected,
    /// The step is not possible between two file systems.
    #[error("the item is on another file system")]
    OtherDisk,
    /// The disk is full.
    #[error("no space left on the disk")]
    Full,
    /// Any other operating system error.
    #[error("{0}")]
    System(String),
}

impl From<Errno> for Reason {
    fn from(errno: Errno) -> Self {
        match errno {
            Errno::ACCESS | Errno::PERM => Self::Permission,
            Errno::NOENT => Self::NotFound,
            Errno::EXIST => Self::Exists,
            Errno::NOTEMPTY => Self::NotEmpty,
            Errno::LOOP => Self::Redirected,
            Errno::XDEV => Self::OtherDisk,
            Errno::NOSPC | Errno::DQUOT => Self::Full,
            other => Self::System(sys::describe(other)),
        }
    }
}
