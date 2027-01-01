//! Files on this computer.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use ferro_core::{FileInfo, Kind, Reason};

use super::{FileReader, FileWriter, Info, SourceStorage, Storage, TargetStorage};
use crate::sys::{self, exact_path, reason_from_io};

pub(crate) struct LocalStorage;

impl Storage for LocalStorage {
    fn read_info(&self, path: &Path) -> Result<Option<Info>, Reason> {
        let meta = match exact_path(path).symlink_metadata() {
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
        Ok(Some((FileInfo { kind, size: meta.len(), modified }, sys::read_mode(&meta))))
    }
}

impl SourceStorage for LocalStorage {
    fn list_folder(&self, path: &Path) -> Result<Vec<(PathBuf, Info)>, Reason> {
        let mut found = Vec::new();
        for entry in std::fs::read_dir(exact_path(path)).map_err(reason_from_io)? {
            let path = path.join(entry.map_err(reason_from_io)?.file_name());
            if let Some(info) = self.read_info(&path)? {
                found.push((path, info));
            }
        }
        Ok(found)
    }

    fn open_file(&self, path: &Path) -> Result<Box<dyn FileReader>, Reason> {
        Ok(Box::new(sys::open_file(&exact_path(path)).map_err(reason_from_io)?))
    }
}

impl TargetStorage for LocalStorage {
    fn check_target(&self, path: &Path) -> Result<(), Reason> {
        sys::check_target(path)
    }

    fn find_stored_path(&self, path: &Path) -> Option<PathBuf> {
        sys::find_stored_path(path)
    }

    fn create_file(&self, path: &Path) -> Result<Box<dyn FileWriter>, Reason> {
        let mut options = sys::make_file_options(0o600);
        let file = options.write(true).create_new(true).open(exact_path(path));
        Ok(Box::new(file.map_err(reason_from_io)?))
    }

    fn create_folder(&self, path: &Path, mode: u32) -> Result<(), Reason> {
        sys::make_folder_builder(mode | 0o700).create(exact_path(path)).map_err(reason_from_io)
    }

    fn rename_without_replacing(&self, part: &Path, target: &Path) -> Result<(), Reason> {
        sys::rename_without_replacing(part, target)
    }

    fn remove_file(&self, path: &Path) -> Result<(), Reason> {
        sys::remove_file(&exact_path(path)).map_err(reason_from_io)
    }

    fn remove_folder(&self, path: &Path) -> Result<(), Reason> {
        std::fs::remove_dir(exact_path(path)).map_err(reason_from_io)
    }

    fn flush_folder(&self, path: &Path) -> Result<(), Reason> {
        sys::flush_folder(path).map_err(reason_from_io)
    }

    fn apply_info(&self, path: &Path, (info, mode): &Info) {
        let _ = OpenOptions::new().write(true).open(exact_path(path)).and_then(|file| {
            file.set_modified(info.modified)?;
            sys::set_mode(&file, *mode)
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
