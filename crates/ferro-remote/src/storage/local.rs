//! Files on this computer.

use std::fs::{DirBuilder, File, OpenOptions, Permissions};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use ferro_core::{FileInfo, Kind, Reason};
use rustix::fs::{AtFlags, CWD, OFlags, RenameFlags};
use rustix::io::Errno;

use super::{FileReader, FileWriter, Info, SourceStorage, Storage, TargetStorage};

pub(crate) struct LocalStorage;

fn reason_from_io(error: std::io::Error) -> Reason {
    match error.raw_os_error() {
        Some(code) => Errno::from_raw_os_error(code).into(),
        None => Reason::System(error.to_string()),
    }
}

impl Storage for LocalStorage {
    fn read_info(&self, path: &Path) -> Result<Option<Info>, Reason> {
        let meta = match path.symlink_metadata() {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(reason_from_io(e)),
        };
        let kind = match meta.file_type() {
            t if t.is_file() => Kind::File,
            t if t.is_dir() => Kind::Folder,
            t if t.is_symlink() => Kind::Link,
            _ => Kind::Special,
        };
        let modified = meta.modified().map_err(reason_from_io)?;
        Ok(Some((FileInfo { kind, size: meta.len(), modified }, meta.mode() & 0o777)))
    }
}

impl SourceStorage for LocalStorage {
    fn list_folder(&self, path: &Path) -> Result<Vec<(PathBuf, Info)>, Reason> {
        let mut found = Vec::new();
        for entry in std::fs::read_dir(path).map_err(reason_from_io)? {
            let path = entry.map_err(reason_from_io)?.path();
            if let Some(info) = self.read_info(&path)? {
                found.push((path, info));
            }
        }
        Ok(found)
    }

    fn open_file(&self, path: &Path) -> Result<Box<dyn FileReader>, Reason> {
        // The item was a file. A link or pipe that took its place is not opened.
        let flags = (OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32;
        let file = OpenOptions::new().read(true).custom_flags(flags).open(path);
        Ok(Box::new(file.map_err(reason_from_io)?))
    }
}

impl TargetStorage for LocalStorage {
    fn create_file(&self, path: &Path) -> Result<Box<dyn FileWriter>, Reason> {
        let file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(path);
        Ok(Box::new(file.map_err(reason_from_io)?))
    }

    fn create_folder(&self, path: &Path, mode: u32) -> Result<(), Reason> {
        DirBuilder::new().mode(mode | 0o700).create(path).map_err(reason_from_io)
    }

    fn rename_without_replacing(&self, part: &Path, target: &Path) -> Result<(), Reason> {
        match rustix::fs::renameat_with(CWD, part, CWD, target, RenameFlags::NOREPLACE) {
            // Some file systems do not know this flag, but have hard links.
            Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {
                rustix::fs::linkat(CWD, part, CWD, target, AtFlags::empty())
                    .and_then(|()| rustix::fs::unlink(part))
                    .map_err(|errno| match errno {
                        Errno::PERM | Errno::OPNOTSUPP | Errno::MLINK => {
                            Reason::System("this file system cannot rename safely".into())
                        }
                        other => other.into(),
                    })
            }
            other => other.map_err(Into::into),
        }
    }

    fn remove_file(&self, path: &Path) -> Result<(), Reason> {
        std::fs::remove_file(path).map_err(reason_from_io)
    }

    fn remove_folder(&self, path: &Path) -> Result<(), Reason> {
        std::fs::remove_dir(path).map_err(reason_from_io)
    }

    fn flush_folder(&self, path: &Path) -> Result<(), Reason> {
        File::open(path).and_then(|folder| folder.sync_all()).map_err(reason_from_io)
    }

    fn apply_info(&self, path: &Path, (info, mode): &Info) {
        let _ = OpenOptions::new().write(true).open(path).and_then(|file| {
            file.set_modified(info.modified)?;
            file.set_permissions(Permissions::from_mode(*mode))
        });
    }
}

impl FileReader for File {
    fn read_block(&mut self, buffer: &mut [u8]) -> Result<usize, Reason> {
        self.read(buffer).map_err(reason_from_io)
    }
}

impl FileWriter for File {
    fn write_block(&mut self, buffer: &[u8]) -> Result<(), Reason> {
        self.write_all(buffer).map_err(reason_from_io)
    }

    fn finish(self: Box<Self>) -> Result<(), Reason> {
        self.sync_all().map_err(reason_from_io)
    }
}
