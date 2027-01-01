//! Where a folder is.

use std::path::PathBuf;
use std::sync::Arc;

use crate::connection::Connection;
use crate::storage::{LocalStorage, ServerStorage, SourceStorage, TargetStorage};
use crate::sys::tidy_server_path;

/// A folder on this computer or on a server.
#[derive(Clone)]
pub struct Place {
    /// The server, or nothing for this computer.
    pub server: Option<Arc<Connection>>,
    /// The path there.
    pub path: PathBuf,
}

impl PartialEq for Place {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path && self.is_on_same_machine(other)
    }
}

impl Place {
    /// A folder on this computer.
    pub fn local(path: impl Into<PathBuf>) -> Self {
        Self { server: None, path: path.into() }
    }

    /// A folder on a server.
    pub fn on(server: &Arc<Connection>, path: impl Into<PathBuf>) -> Self {
        Self { server: Some(Arc::clone(server)), path: tidy_server_path(path.into()) }
    }

    /// Another folder on the same machine.
    pub fn with_path(&self, path: impl Into<PathBuf>) -> Self {
        match &self.server {
            Some(server) => Self::on(server, path),
            None => Self::local(path),
        }
    }

    /// The folder above, except for the root folder.
    pub fn parent(&self) -> Option<Self> {
        self.path.parent().map(|parent| self.with_path(parent))
    }

    /// It is on this computer.
    pub fn is_local(&self) -> bool {
        self.server.is_none()
    }

    /// It is on the server of this connection.
    pub fn uses(&self, connection: &Arc<Connection>) -> bool {
        self.server.as_ref().is_some_and(|server| Arc::ptr_eq(server, connection))
    }

    /// Both are on this computer, or use the same connection.
    pub fn is_on_same_machine(&self, other: &Self) -> bool {
        match &self.server {
            Some(server) => other.uses(server),
            None => other.is_local(),
        }
    }

    pub(crate) fn source_storage(&self) -> Box<dyn SourceStorage> {
        match &self.server {
            Some(server) => Box::new(ServerStorage(Arc::clone(server))),
            None => Box::new(LocalStorage),
        }
    }

    pub(crate) fn target_storage(&self) -> Box<dyn TargetStorage> {
        match &self.server {
            Some(server) => Box::new(ServerStorage(Arc::clone(server))),
            None => Box::new(LocalStorage),
        }
    }
}
