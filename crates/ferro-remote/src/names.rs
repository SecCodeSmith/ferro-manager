//! Renaming and creating folders on a server.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ferro_core::{Error, Reason};

use crate::connection::Connection;
use crate::storage::{ServerStorage, Storage, TargetStorage};
use crate::sys::make_server_name;

/// The server takes away what its own rules forbid.
const FOLDER_MODE: u32 = 0o777;

impl Connection {
    /// Gives an item another name in its folder, and returns the new path. Another item with this
    /// name is never replaced.
    pub fn rename_item(self: &Arc<Self>, source: &Path, name: &OsStr) -> Result<PathBuf, Error> {
        let stored = make_server_name(name)?;
        let storage = ServerStorage(Arc::clone(self));
        let fail = |reason| explain(source, name, reason);
        storage.read_info(source).map_err(fail)?.ok_or_else(|| fail(Reason::NotFound))?;
        let target = storage.beside(source, &stored);
        storage.rename_without_replacing(source, &target).map_err(fail)?;
        Ok(target)
    }

    /// Creates a folder, and returns its path.
    pub fn create_folder(self: &Arc<Self>, parent: &Path, name: &OsStr) -> Result<PathBuf, Error> {
        let stored = make_server_name(name)?;
        let storage = ServerStorage(Arc::clone(self));
        let path = storage.join(parent, &stored);
        let result = storage.create_folder(&path, FOLDER_MODE);
        result.map_err(|reason| explain(&path, name, reason))?;
        Ok(path)
    }
}

fn explain(path: &Path, name: &OsStr, reason: Reason) -> Error {
    match reason {
        Reason::Exists => Error::NameInUse(name.to_os_string()),
        reason => Error::Path { path: path.to_path_buf(), reason },
    }
}
