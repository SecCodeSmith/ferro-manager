//! Putting new content into a file of a server, so that the old or the new version is always
//! complete there.

use std::io::{Read, Seek};
use std::path::Path;
use std::sync::Arc;

use ferro_core::{FileInfo, Reason};
use ssh2::{FileStat, OpenFlags, OpenType};

use crate::connection::{Connection, make_attributes};
use crate::edit::SaveError;
use crate::error::Error;
use crate::files::random_name;
use crate::storage::{FileWriter, ServerStorage, Storage, TargetStorage, replace_in_steps};
use crate::sys::to_server;

const BLOCK: usize = 256 * 1024;

/// Content that can be read a second time, if the first way of writing was not possible.
pub trait Content: Read + Seek {}

impl<T: Read + Seek> Content for T {}

pub(crate) fn read_mode(stat: &FileStat) -> u32 {
    stat.perm.unwrap_or(0o600) & 0o7777
}

pub(crate) struct Upload<'a> {
    server: &'a Arc<Connection>,
    target: &'a Path,
    content: &'a mut dyn Content,
    size: u64,
    mode: u32,
    is_half_written: bool,
}

impl<'a> Upload<'a> {
    /// A new file gets the permissions `mode`. An existing one keeps its own.
    pub(crate) fn new(
        server: &'a Arc<Connection>,
        target: &'a Path,
        content: &'a mut dyn Content,
        size: u64,
        mode: u32,
    ) -> Self {
        Self { server, target, content, size, mode, is_half_written: false }
    }

    /// The permissions that the file has now.
    pub(crate) fn mode(&self) -> u32 {
        self.mode
    }

    /// Writing into the file itself broke off.
    pub(crate) fn is_half_written(&self) -> bool {
        self.is_half_written
    }

    /// Creates the file. It never replaces another item.
    pub(crate) fn create(&mut self) -> Result<FileInfo, SaveError> {
        self.put_in_place(None)
    }

    /// Replaces the file, if it is still as `there` says.
    pub(crate) fn replace(&mut self, there: FileInfo) -> Result<FileInfo, SaveError> {
        let sftp = self.server.sftp()?;
        let path = to_server(self.target)?;
        let fail = |e: ssh2::Error| self.server.explain_error(&e);
        // A file that is write-protected stays as it is, even if its folder allows a new one.
        drop(sftp.open_mode(&*path, OpenFlags::WRITE, 0, OpenType::File).map_err(fail)?);
        let old = sftp.stat(&path).map_err(fail)?;
        self.mode = read_mode(&old);
        match self.put_in_place(Some((&old, there))) {
            // The folder is protected, or the new file would belong to somebody else.
            Err(SaveError::Failed(Reason::Permission)) => self.write_into(),
            other => other,
        }
    }

    /// Writes a complete new file and then gives it its name. With `old` it takes the place of this
    /// file, which must still be the same.
    fn put_in_place(&mut self, old: Option<(&FileStat, FileInfo)>) -> Result<FileInfo, SaveError> {
        let storage = ServerStorage(Arc::clone(self.server));
        let name = |end| random_name(end).map_err(|e| Reason::System(e.to_string()));
        let (part, aside) = (
            storage.beside(self.target, name("part")?.as_ref()),
            storage.beside(self.target, name("old")?.as_ref()),
        );
        let file = storage.create_file(&part)?;
        let result = self.write_all(file).map_err(SaveError::from).and_then(|()| {
            self.take_over_attributes(&part, old.map(|(stat, _)| stat))?;
            let info = self.check_size(&part)?;
            match old {
                None => storage.rename_without_replacing(&part, self.target)?,
                Some((_, there)) => {
                    if storage.read_info(self.target)?.map(|(info, _)| info) != Some(there) {
                        return Err(SaveError::ServerChanged);
                    }
                    replace_in_steps(&storage, &part, self.target, &aside)?;
                }
            }
            Ok(info)
        });
        if result.is_err() {
            // Only Ferro created a file with this name.
            let _ = storage.remove_file(&part);
        }
        result
    }

    fn write_all(&mut self, mut file: Box<dyn FileWriter>) -> Result<(), Reason> {
        let fail = |e: std::io::Error| Reason::System(e.to_string());
        self.content.rewind().map_err(fail)?;
        let mut block = vec![0; BLOCK];
        loop {
            match self.content.read(&mut block).map_err(fail)? {
                0 => return file.finish(),
                length => file.write_block(&block[..length])?,
            }
        }
    }

    /// Gives a new file the owner and the permissions of the old one.
    fn take_over_attributes(&self, part: &Path, old: Option<&FileStat>) -> Result<(), Reason> {
        let sftp = self.server.sftp()?;
        let part = &*to_server(part)?;
        let fail = |e: ssh2::Error| self.server.explain_error(&e);
        if let Some(old) = old {
            let new = sftp.stat(part).map_err(fail)?;
            if (new.uid, new.gid) != (old.uid, old.gid) {
                let owner = FileStat { uid: old.uid, gid: old.gid, ..make_attributes(None, None) };
                sftp.setstat(part, owner).map_err(|e| match fail(e) {
                    _ if self.server.is_lost() => Reason::System(Error::Lost.to_string()),
                    // Servers use different words for it.
                    _ => Reason::Permission,
                })?;
            }
        }
        sftp.setstat(part, make_attributes(Some(self.mode), None)).map_err(fail)
    }

    /// Writes into the file itself. If this breaks off, only the sender has the whole content.
    fn write_into(&mut self) -> Result<FileInfo, SaveError> {
        let storage = ServerStorage(Arc::clone(self.server));
        let file = storage.open_for_rewriting(self.target)?;
        self.is_half_written = true;
        self.write_all(file)?;
        let info = self.check_size(self.target)?;
        self.is_half_written = false;
        Ok(info)
    }

    fn check_size(&self, path: &Path) -> Result<FileInfo, Reason> {
        match self.server.read_info(path)? {
            Some((info, _)) if info.size == self.size => Ok(info),
            _ => Err(Reason::Checksum),
        }
    }
}
