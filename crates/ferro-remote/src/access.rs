//! Single steps with the files of a server, for programs that use them through Ferro.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ferro_core::{FileInfo, Kind, Reason, Status};

use crate::connection::{Connection, Item, read_attributes};
use crate::edit::SaveError;
use crate::place::Place;
use crate::removal::Removal;
use crate::storage::{ServerStorage, Storage, TargetStorage, replace_in_steps};
use crate::sys::{find_real_path, from_server, make_server_name, to_server};
use crate::upload::{Content, Upload};

/// The usual permissions of a new file.
const FILE_MODE: u32 = 0o644;
const FOLDER_MODE: u32 = 0o755;
/// Any of the permissions to write.
const WRITE: u32 = 0o222;

/// An item as a program sees it that follows links.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Details {
    /// Kind, size and time. Those of the target for a link, unless it is broken.
    pub info: FileInfo,
    /// The item itself is a link.
    pub is_link: bool,
    /// Somebody may write to it.
    pub is_writable: bool,
}

impl Item {
    /// Somebody may write to it.
    pub fn is_writable(&self) -> bool {
        self.mode & WRITE != 0
    }
}

/// An open file of a server. It keeps the connection open.
pub struct ServerReader {
    file: ssh2::File,
    server: Arc<Connection>,
}

impl Read for ServerReader {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.server.is_lost() {
            return Err(std::io::Error::other(crate::Error::Lost));
        }
        self.file.read(buffer)
    }
}

impl Connection {
    /// The path of `/a/b` on a server. A part such as `..` is refused.
    pub fn read_path(text: &str) -> Result<PathBuf, Reason> {
        let parts = text.split('/').filter(|part| !part.is_empty());
        parts.into_iter().try_fold(from_server("/".into()), |folder, name| {
            let name = make_server_name(name.as_ref());
            let name = name.map_err(|e| Reason::System(e.to_string()))?;
            Ok(crate::sys::tidy_server_path(folder.join(name)))
        })
    }

    /// The path or name as the server has it, if it is text.
    pub fn write_path(path: &Path) -> Option<String> {
        to_server(path).ok()?.to_str().map(ToString::to_string)
    }

    /// Whether a name is in use, even by a broken link.
    pub fn has_item(&self, path: &Path) -> Result<bool, Reason> {
        Ok(self.read_info(path)?.is_some())
    }

    /// Details of an item, or nothing if there is none.
    pub fn read_details(&self, path: &Path) -> Result<Option<Details>, Reason> {
        let Some((info, mode)) = self.read_info(path)? else { return Ok(None) };
        let (mut info, mut mode, is_link) = (info, mode, info.kind == Kind::Link);
        if is_link && let Ok(stat) = self.sftp()?.stat(&to_server(path)?) {
            (info, mode) = read_attributes(&stat);
        }
        Ok(Some(Details { info, is_link, is_writable: mode & WRITE != 0 }))
    }

    /// Opens a file for reading from this position on.
    pub fn open_file(self: &Arc<Self>, path: &Path, from: u64) -> Result<ServerReader, Reason> {
        let fail = |e: ssh2::Error| self.explain_error(&e);
        let (sftp, path) = (self.sftp()?, to_server(path)?);
        // A pipe would block for ever.
        if !sftp.stat(&path).map_err(fail)?.is_file() {
            return Err(Reason::Special);
        }
        let mut file = sftp.open(&*path).map_err(fail)?;
        file.seek(SeekFrom::Start(from)).map_err(|e| self.explain_io_error(&e))?;
        Ok(ServerReader { file, server: Arc::clone(self) })
    }

    /// Creates a file or replaces its content. A link stays, and its target gets the content.
    pub fn write_file(
        self: &Arc<Self>,
        path: &Path,
        content: &mut dyn Content,
        size: u64,
    ) -> Result<(), SaveError> {
        let Some((info, _)) = self.read_info(path)? else {
            return Upload::new(self, path, content, size, FILE_MODE).create().map(drop);
        };
        let (path, info) = if info.kind == Kind::Link {
            let real = find_real_path(self.sftp()?, &to_server(path)?);
            let real = from_server(real.map_err(|e| self.explain_error(&e))?);
            let info = self.read_info(&real)?.ok_or(Reason::NotFound)?.0;
            (real, info)
        } else {
            (path.to_path_buf(), info)
        };
        if info.kind != Kind::File {
            return Err(Reason::Exists.into());
        }
        Upload::new(self, &path, content, size, FILE_MODE).replace(info).map(drop)
    }

    /// Creates an empty folder.
    pub fn make_folder(self: &Arc<Self>, path: &Path) -> Result<(), Reason> {
        ServerStorage(Arc::clone(self)).create_folder(path, FOLDER_MODE)
    }

    /// Moves an item on the server. With `replace` a file takes the place of another file.
    pub fn move_item(
        self: &Arc<Self>,
        source: &Path,
        target: &Path,
        replace: bool,
    ) -> Result<(), Reason> {
        let storage = ServerStorage(Arc::clone(self));
        let (from, _) = storage.read_info(source)?.ok_or(Reason::NotFound)?;
        if source == target {
            return Ok(());
        }
        match storage.read_info(target)? {
            None => storage.rename_without_replacing(source, target),
            Some((to, _)) if replace && from.kind != Kind::Folder && to.kind != Kind::Folder => {
                let name = crate::files::random_name("old");
                let name = name.map_err(|e| Reason::System(e.to_string()))?;
                replace_in_steps(&storage, source, target, &storage.beside(target, name.as_ref()))
            }
            Some(_) => Err(Reason::Exists),
        }
    }

    /// Removes an item with everything inside. Nothing comes back.
    pub fn remove_item(self: &Arc<Self>, path: &Path) -> Result<(), Reason> {
        let plan = Removal::plan(&Place::on(self, path), &[path.to_path_buf()]);
        let transfer = plan
            .map_err(|e| match e {
                ferro_core::Error::Path { reason, .. } => reason,
                other => Reason::System(other.to_string()),
            })?
            .start();
        let report = transfer.wait();
        let failed = report.items.into_iter().find(|item| item.status == Status::Failed);
        failed.map_or(Ok(()), |item| Err(item.reason.unwrap_or(Reason::NotEmpty)))
    }
}
