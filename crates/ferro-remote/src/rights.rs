//! Permissions, owners and links on a server.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use ferro_core::{Kind, Reason};
use ssh2::{ErrorCode, FileStat};

use crate::connection::{Connection, make_attributes, read_attributes};
use crate::sys::{
    find_real_path, from_server, make_server_name, read_server_link, tidy_server_path, to_server,
};

/// Who may use an item, here or on a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rights {
    /// What the item itself is. A link is not followed.
    pub kind: Kind,
    /// The permissions with setuid, setgid and sticky.
    pub mode: u32,
    /// The number of the user.
    pub owner: u32,
    /// The number of the group.
    pub group: u32,
}

impl Connection {
    /// The permissions and the owner of the item itself.
    pub fn read_rights(&self, path: &Path) -> Result<Rights, Reason> {
        let stat = self.sftp()?.lstat(&to_server(path)?).map_err(|e| self.explain_error(&e))?;
        let (Some(mode), Some(owner), Some(group)) = (stat.perm, stat.uid, stat.gid) else {
            return Err(Reason::System("this server does not tell the permissions".into()));
        };
        Ok(Rights { kind: read_attributes(&stat).0.kind, mode: mode & 0o7777, owner, group })
    }

    /// Sets the permissions. The server follows a link, so the caller looks at the item first.
    pub fn set_mode(&self, path: &Path, mode: u32) -> Result<(), Reason> {
        self.set_attributes(path, make_attributes(Some(mode), None))
    }

    /// Sets the owner and the group. SFTP always sends both. The server follows a link.
    pub fn set_owner(&self, path: &Path, owner: u32, group: u32) -> Result<(), Reason> {
        let same = make_attributes(None, None);
        self.set_attributes(path, FileStat { uid: Some(owner), gid: Some(group), ..same })
    }

    fn set_attributes(&self, path: &Path, attributes: FileStat) -> Result<(), Reason> {
        let result = self.sftp()?.setstat(&to_server(path)?, attributes);
        result.map_err(|e| self.explain_error(&e))
    }

    /// The path of a folder without links.
    pub fn find_real_folder(&self, folder: &Path) -> Result<PathBuf, Reason> {
        let real = find_real_path(self.sftp()?, &to_server(folder)?);
        Ok(from_server(real.map_err(|e| self.explain_error(&e))?))
    }

    /// Creates a symbolic link with exactly this target. Another item with the name is never
    /// replaced.
    pub fn create_link(&self, folder: &Path, name: &OsStr, target: &Path) -> Result<(), Reason> {
        let name = make_server_name(name).map_err(|e| Reason::System(e.to_string()))?;
        let link = tidy_server_path(folder.join(name));
        let target = tidy_server_path(target.to_path_buf());
        let (target, sent) = (to_server(&target)?, to_server(&link)?);
        if self.read_info(&link)?.is_some() {
            return Err(Reason::Exists);
        }
        let sftp = self.sftp()?;
        // OpenSSH has the two paths in another order than the standard, and others do the same.
        // The answer is not used: libssh2 1.11.0 takes the number of the request for it.
        if let Err(e) = sftp.symlink(&target, &sent)
            && !matches!(e.code(), ErrorCode::SFTP(_) | ErrorCode::Session(-31))
        {
            return Err(self.explain_error(&e));
        }
        match self.read_info(&link)? {
            Some(_) if read_server_link(sftp, &sent) == *target => Ok(()),
            Some(_) => Err(Reason::Exists),
            None => Err(Reason::System(
                "the server did not create the link, maybe because you have no permission there"
                    .into(),
            )),
        }
    }
}
