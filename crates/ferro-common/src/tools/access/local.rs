//! Items on this computer. Each one stays open while it is changed, so that no swapped link can
//! lead somewhere else.

use std::ffi::{OsStr, OsString};
use std::fs::Permissions;
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{PermissionsExt, chown};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ferro_core::{Kind, Reason};
use ferro_remote::Rights;
use rustix::fs::{CWD, Dir, FileType, Mode, OFlags, fstat, openat};
use rustix::io::Errno;

use super::Item;

/// An item that is open only for its details. This needs no permission to read it.
struct Open(OwnedFd);

pub fn open(path: &Path) -> Result<Box<dyn Item>, Reason> {
    open_at(CWD, path.as_os_str())
}

fn open_at(folder: impl AsFd, name: &OsStr) -> Result<Box<dyn Item>, Reason> {
    let flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    Ok(Box::new(Open(openat(folder, name, flags, Mode::empty())?)))
}

fn explain(error: std::io::Error) -> Reason {
    Errno::from_io_error(&error).map_or_else(|| Reason::System(error.to_string()), Into::into)
}

impl Open {
    /// Leads to the open item itself, whatever has its name now.
    fn path(&self) -> PathBuf {
        format!("/proc/self/fd/{}", self.0.as_raw_fd()).into()
    }
}

impl Item for Open {
    fn read(&self) -> Result<Rights, Reason> {
        let stat = fstat(&self.0)?;
        let kind = match FileType::from_raw_mode(stat.st_mode) {
            FileType::RegularFile => Kind::File,
            FileType::Directory => Kind::Folder,
            FileType::Symlink => Kind::Link,
            _ => Kind::Special,
        };
        let mode = Mode::from_raw_mode(stat.st_mode).bits();
        Ok(Rights { kind, mode, owner: stat.st_uid, group: stat.st_gid })
    }

    fn read_names(&self) -> Result<Vec<OsString>, Reason> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let folder = openat(&self.0, ".", flags, Mode::empty())?;
        let mut names = Vec::new();
        for entry in Dir::new(folder)? {
            let entry = entry?;
            let name = entry.file_name().to_bytes();
            if name != b"." && name != b".." {
                names.push(OsStr::from_bytes(name).to_os_string());
            }
        }
        Ok(names)
    }

    fn open(&self, name: &OsStr) -> Result<Box<dyn Item>, Reason> {
        open_at(&self.0, name)
    }

    fn set_owner(&self, owner: u32, group: u32) -> Result<(), Reason> {
        chown(self.path(), Some(owner), Some(group)).map_err(explain)
    }

    fn set_mode(&self, mode: u32) -> Result<(), Reason> {
        std::fs::set_permissions(self.path(), Permissions::from_mode(mode)).map_err(explain)
    }
}

/// Asks the system for a user or a group, because not all of them are in the files.
pub fn ask_system(file: &str, key: &str) -> Option<String> {
    // It would be an option.
    if key.starts_with('-') {
        return None;
    }
    let mut command = Command::new("getent");
    let command = command.args([file, key]).stdin(Stdio::null()).stderr(Stdio::null());
    String::from_utf8(command.output().ok()?.stdout).ok()
}
