//! Looking into a file on a server, and editing it as a copy on this computer.

use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ferro_core::{FileInfo, Kind, Reason};
use ssh2::{FileStat, OpenFlags, OpenType};

use crate::connection::{Connection, make_attributes, read_attributes};
use crate::error::Error;
use crate::files::{create_private_file, create_private_folder, random_name};
use crate::storage::{ServerStorage, Storage, TargetStorage, find_free_path, replace_in_steps};
use crate::sys::{self, to_server};

/// Larger files are copied as a job, which can be paused and shows its progress.
const LARGEST: u64 = 100 << 20;

/// Why an edited file did not reach the server. The copy on this computer is still complete.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SaveError {
    /// Somebody changed or removed the file on the server since it was read.
    #[error("the file was changed on the server")]
    ServerChanged,
    /// The editor is still writing. Try again a little later.
    #[error("the editor is still writing")]
    StillWriting,
    /// Something else went wrong.
    #[error("{0}")]
    Failed(#[from] Reason),
}

/// Tells whether a file on this computer was written again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp(sys::Version);

impl Stamp {
    fn read(path: &Path) -> std::io::Result<Self> {
        sys::read_version(path).map(Self)
    }
}

/// A file of a server in a private folder on this computer.
///
/// The folder is removed when this is dropped, unless it has changes that the server lacks.
#[derive(Debug)]
pub struct WorkingCopy {
    server: Arc<Connection>,
    /// The file itself, even if it was opened through a link.
    path: PathBuf,
    /// The file on the server as it was read or saved last.
    known: FileInfo,
    mode: u32,
    /// Writing into the file broke off, so it differs from `known` because of Ferro.
    is_half_saved: bool,
    folder: PathBuf,
    local: PathBuf,
    saved: Option<Stamp>,
}

impl Drop for WorkingCopy {
    fn drop(&mut self) {
        // A copy that exists but cannot be looked at may have changes.
        let is_unknown = Stamp::read(&self.local)
            .is_err_and(|e| !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory));
        if !is_unknown && !self.has_changes() {
            // Ferro created this folder for this file only.
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }
}

fn from_reason(reason: Reason) -> Error {
    Error::Invalid(reason.to_string())
}

fn read_mode(stat: &FileStat) -> u32 {
    stat.perm.unwrap_or(0o600) & 0o7777
}

impl Connection {
    /// Reads at most `limit` bytes from the beginning of a file.
    pub fn read_beginning(&self, path: &Path, limit: u64) -> Result<Vec<u8>, Error> {
        self.check_is_file(path)?;
        self.read_bytes(path, limit).map_err(from_reason)
    }

    /// A pipe would block for ever.
    fn check_is_file(&self, path: &Path) -> Result<FileStat, Error> {
        let stat = self
            .sftp()
            .and_then(|sftp| sftp.stat(&to_server(path)?).map_err(|e| self.explain_error(&e)));
        let stat = stat.map_err(from_reason)?;
        match read_attributes(&stat).0.kind {
            Kind::File => Ok(stat),
            Kind::Folder => Err(Error::Invalid("this is a folder. Enter opens it".into())),
            _ => Err(Error::Invalid("this is a special file and cannot be shown".into())),
        }
    }

    fn read_bytes(&self, path: &Path, limit: u64) -> Result<Vec<u8>, Reason> {
        let file = self.sftp()?.open(&*to_server(path)?).map_err(|e| self.explain_error(&e))?;
        let mut bytes = Vec::new();
        // Larger steps let the server answer without waiting for each question.
        let mut file = std::io::BufReader::with_capacity(256 * 1024, file.take(limit));
        file.read_to_end(&mut bytes).map_err(|e| self.explain_io_error(&e))?;
        Ok(bytes)
    }
}

impl WorkingCopy {
    /// Copies a file of a server into a new folder below `root`.
    pub fn fetch(server: &Arc<Connection>, path: &Path, root: &Path) -> Result<Self, Error> {
        let stat = server.check_is_file(path)?;
        let known = read_attributes(&stat).0;
        if known.size > LARGEST {
            let text = "this file is very large. Copy it to this computer first";
            return Err(Error::Invalid(text.into()));
        }
        let name = path.file_name().ok_or_else(|| from_reason(Reason::NotFound))?;
        sys::check_target(Path::new(name)).map_err(from_reason)?;
        // Saving must replace the file and not the link to it.
        let real = server.sftp().and_then(|sftp| {
            sys::find_real_path(sftp, &to_server(path)?).map_err(|e| server.explain_error(&e))
        });
        let real = sys::from_server(real.map_err(from_reason)?);
        let bytes = server.read_bytes(&real, LARGEST + 1).map_err(from_reason)?;
        let after = server.read_info(&real).map_err(from_reason)?;
        if bytes.len() as u64 != known.size || after.map(|(info, _)| info) != Some(known) {
            return Err(from_reason(Reason::Changed));
        }
        let folder = root.join(random_name("edit")?);
        let local = folder.join(name);
        create_private_folder(&folder)?;
        // From here on, dropping it cleans up.
        let mut copy = Self {
            server: Arc::clone(server),
            path: real,
            known,
            mode: read_mode(&stat),
            is_half_saved: false,
            folder,
            local,
            saved: None,
        };
        create_private_file(&copy.local, &bytes, 0o600)?;
        copy.saved = copy.stamp();
        Ok(copy)
    }

    /// The copy on this computer.
    pub fn local_path(&self) -> &Path {
        &self.local
    }

    /// The file on the server.
    pub fn server_path(&self) -> &Path {
        &self.path
    }

    /// The server of the file.
    pub fn server(&self) -> &Arc<Connection> {
        &self.server
    }

    /// Uses a new connection to the same server, after the old one was lost.
    pub fn use_connection(&mut self, server: Arc<Connection>) {
        self.server = server;
    }

    /// What the copy looks like now, or nothing while it does not exist.
    pub fn stamp(&self) -> Option<Stamp> {
        Stamp::read(&self.local).ok()
    }

    /// The copy was written since it was read or saved last.
    pub fn has_changes(&self) -> bool {
        self.stamp().is_some_and(|now| Some(now) != self.saved)
    }

    /// Replaces the file on the server. With `even_if_changed` a newer version there is replaced
    /// as well.
    pub fn save(&mut self, even_if_changed: bool) -> Result<(), SaveError> {
        let (content, stamp) = self.read_local()?;
        let storage = ServerStorage(Arc::clone(&self.server));
        let there = storage.read_info(&self.path)?.map(|(info, _)| info);
        if !even_if_changed && !self.is_half_saved && there != Some(self.known) {
            return Err(SaveError::ServerChanged);
        }
        self.known = match there {
            None => self.upload(&content, &self.path, None)?,
            Some(info) if info.kind == Kind::File => self.replace(&content, info)?,
            Some(_) => return Err(Reason::Exists.into()),
        };
        self.is_half_saved = false;
        self.saved = Some(stamp);
        Ok(())
    }

    /// Saves it under a free name, and leaves the file on the server as it is.
    pub fn save_as_other(&mut self) -> Result<(), SaveError> {
        let (content, stamp) = self.read_local()?;
        let path = find_free_path(&ServerStorage(Arc::clone(&self.server)), &self.path, false)?;
        self.known = self.upload(&content, &path, None)?;
        self.path = path;
        self.is_half_saved = false;
        self.saved = Some(stamp);
        Ok(())
    }

    /// The content, if the editor did not write at the same time.
    fn read_local(&self) -> Result<(Vec<u8>, Stamp), SaveError> {
        let fail = |e: std::io::Error| match sys::is_in_use(&e) {
            true => SaveError::StillWriting,
            false => SaveError::Failed(Reason::System(e.to_string())),
        };
        let stamp = Stamp::read(&self.local).map_err(fail)?;
        let content = std::fs::read(&self.local).map_err(fail)?;
        if self.stamp() != Some(stamp) || content.len() as u64 != stamp.0.size {
            return Err(SaveError::StillWriting);
        }
        Ok((content, stamp))
    }

    fn replace(&mut self, content: &[u8], there: FileInfo) -> Result<FileInfo, SaveError> {
        let server = Arc::clone(&self.server);
        let sftp = server.sftp()?;
        let path = to_server(&self.path)?;
        let fail = |e: ssh2::Error| server.explain_error(&e);
        // A file that is write-protected stays as it is, even if its folder allows a new one.
        drop(sftp.open_mode(&*path, OpenFlags::WRITE, 0, OpenType::File).map_err(fail)?);
        let old = sftp.stat(&path).map_err(fail)?;
        self.mode = read_mode(&old);
        match self.upload(content, &self.path, Some((&old, there))) {
            // The folder is protected, or the new file would belong to somebody else.
            Err(SaveError::Failed(Reason::Permission)) => self.write_into(content),
            other => other,
        }
    }

    /// Writes a complete new file and then gives it its name. With `old` it takes the place of this
    /// file, which must still be the same.
    fn upload(
        &self,
        content: &[u8],
        target: &Path,
        old: Option<(&FileStat, FileInfo)>,
    ) -> Result<FileInfo, SaveError> {
        let storage = ServerStorage(Arc::clone(&self.server));
        let name = |end| random_name(end).map_err(|e| Reason::System(e.to_string()));
        let (part, aside) = (
            storage.beside(target, name("part")?.as_ref()),
            storage.beside(target, name("old")?.as_ref()),
        );
        let mut file = storage.create_file(&part)?;
        let written = file.write_block(content).and_then(|()| file.finish());
        let result = written.map_err(SaveError::from).and_then(|()| {
            self.take_over_attributes(&part, old.map(|(stat, _)| stat))?;
            let info = self.check_size(&part, content)?;
            match old {
                None => storage.rename_without_replacing(&part, target)?,
                Some((_, there)) => {
                    if storage.read_info(target)?.map(|(info, _)| info) != Some(there) {
                        return Err(SaveError::ServerChanged);
                    }
                    replace_in_steps(&storage, &part, target, &aside)?;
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

    /// Writes into the file itself. If this breaks off, the copy on this computer is complete.
    fn write_into(&mut self, content: &[u8]) -> Result<FileInfo, SaveError> {
        self.is_half_saved = true;
        let storage = ServerStorage(Arc::clone(&self.server));
        let mut file = storage.open_for_rewriting(&self.path)?;
        file.write_block(content)?;
        file.finish()?;
        Ok(self.check_size(&self.path, content)?)
    }

    fn check_size(&self, path: &Path, content: &[u8]) -> Result<FileInfo, Reason> {
        match self.server.read_info(path)? {
            Some((info, _)) if info.size == content.len() as u64 => Ok(info),
            _ => Err(Reason::Checksum),
        }
    }
}
