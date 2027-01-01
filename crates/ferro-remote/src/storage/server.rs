//! Files on a server, over SFTP.

use std::ffi::OsStr;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ferro_core::Reason;
use ssh2::{OpenFlags, OpenType, RenameFlags};

use super::{FileReader, FileWriter, Info, SourceStorage, Storage, TargetStorage};
use crate::connection::{Connection, make_attributes};
use crate::sys::{tidy_server_path, to_server};

pub(crate) struct ServerStorage(pub(crate) Arc<Connection>);

/// An open file. It keeps the connection open.
struct ServerFile {
    file: ssh2::File,
    server: Arc<Connection>,
}

impl ServerStorage {
    fn keep_open(&self, file: ssh2::File) -> Box<ServerFile> {
        Box::new(ServerFile { file, server: Arc::clone(&self.0) })
    }

    /// Empties an existing file for new content. Its owner and permissions stay.
    pub(crate) fn open_for_rewriting(&self, path: &Path) -> Result<Box<dyn FileWriter>, Reason> {
        let flags = OpenFlags::WRITE | OpenFlags::TRUNCATE;
        let file = self.0.sftp()?.open_mode(&to_server(path)?, flags, 0, OpenType::File);
        Ok(self.keep_open(file.map_err(|e| self.0.explain_error(&e))?))
    }

    /// Older servers say only "failure" when a name is in use.
    fn explain_failure(&self, path: &Path, error: &ssh2::Error) -> Reason {
        let reason = self.0.explain_error(error);
        match self.read_info(path) {
            Ok(Some(_)) => Reason::Exists,
            _ => reason,
        }
    }
}

impl Storage for ServerStorage {
    fn is_lost(&self) -> bool {
        self.0.is_lost()
    }

    fn read_info(&self, path: &Path) -> Result<Option<Info>, Reason> {
        self.0.read_info(path)
    }

    fn join(&self, folder: &Path, name: &OsStr) -> PathBuf {
        tidy_server_path(folder.join(name))
    }
}

impl SourceStorage for ServerStorage {
    fn list_folder(&self, path: &Path) -> Result<Vec<(PathBuf, Info)>, Reason> {
        let items = self.0.list_folder(path)?.into_iter();
        Ok(items.map(|item| (self.join(path, &item.name), (item.info, item.mode))).collect())
    }

    fn open_file(&self, path: &Path) -> Result<Box<dyn FileReader>, Reason> {
        let file = self.0.sftp()?.open(&to_server(path)?).map_err(|e| self.0.explain_error(&e))?;
        Ok(self.keep_open(file))
    }
}

impl TargetStorage for ServerStorage {
    fn create_file(&self, path: &Path) -> Result<Box<dyn FileWriter>, Reason> {
        let flags = OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUSIVE;
        let file = self.0.sftp()?.open_mode(&to_server(path)?, flags, 0o600, OpenType::File);
        Ok(self.keep_open(file.map_err(|e| self.0.explain_error(&e))?))
    }

    fn create_folder(&self, path: &Path, mode: u32) -> Result<(), Reason> {
        let result = self.0.sftp()?.mkdir(&to_server(path)?, (mode | 0o700) as i32);
        result.map_err(|e| self.explain_failure(path, &e))
    }

    fn rename_without_replacing(&self, part: &Path, target: &Path) -> Result<(), Reason> {
        // A plain rename of SFTP version 3 fails if the name is in use, but some servers replace
        // the item. So the name is checked first.
        if self.read_info(target)?.is_some() {
            return Err(Reason::Exists);
        }
        let result = self.0.sftp()?.rename(
            &to_server(part)?,
            &to_server(target)?,
            Some(RenameFlags::empty()),
        );
        result.map_err(|e| self.explain_failure(target, &e))
    }

    fn remove_file(&self, path: &Path) -> Result<(), Reason> {
        self.0.sftp()?.unlink(&to_server(path)?).map_err(|e| self.0.explain_error(&e))
    }

    fn remove_folder(&self, path: &Path) -> Result<(), Reason> {
        self.0.sftp()?.rmdir(&to_server(path)?).map_err(|e| match self.0.explain_error(&e) {
            // Most servers say only "failure".
            Reason::System(_) if self.list_folder(path).is_ok_and(|items| !items.is_empty()) => {
                Reason::NotEmpty
            }
            reason => reason,
        })
    }

    fn flush_folder(&self, _: &Path) -> Result<(), Reason> {
        // SFTP has no request for it.
        Ok(())
    }

    fn apply_info(&self, path: &Path, (info, mode): &Info) {
        if let (Ok(sftp), Ok(path)) = (self.0.sftp(), to_server(path)) {
            let _ = sftp.setstat(&path, make_attributes(Some(*mode), Some(info.modified)));
        }
    }
}

impl FileReader for ServerFile {
    fn read_block(&mut self, buffer: &mut [u8]) -> Result<usize, Reason> {
        self.file.read(buffer).map_err(|e| self.server.explain_io_error(&e))
    }
}

impl FileWriter for ServerFile {
    fn write_block(&mut self, buffer: &[u8]) -> Result<(), Reason> {
        self.file.write_all(buffer).map_err(|e| self.server.explain_io_error(&e))
    }

    fn finish(mut self: Box<Self>) -> Result<(), Reason> {
        // Not every server can flush to its disk. The size is compared afterwards.
        let _ = self.file.fsync();
        self.file.close().map_err(|e| self.server.explain_error(&e))
    }
}
