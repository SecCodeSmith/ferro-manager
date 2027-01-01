//! Items in the trash. Each system has its own kind of trash, see [`crate::sys::trash`].

use std::path::PathBuf;

use crate::fsx::Kind;
pub(crate) use crate::sys::trash::{find_trash, list_entries, remove_info};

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
