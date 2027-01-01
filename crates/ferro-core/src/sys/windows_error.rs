//! Errors of Windows with the meanings that the jobs know.

use std::io;

use winsafe::co::ERROR;

/// An error. Known meanings have the number that Linux uses, so that the jobs and the tests can
/// name them on both systems. Every other error is the negative number of Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Errno(i32);

impl Errno {
    pub const PERM: Self = Self(1);
    pub const NOENT: Self = Self(2);
    pub const IO: Self = Self(5);
    pub const ACCESS: Self = Self(13);
    pub const EXIST: Self = Self(17);
    pub const XDEV: Self = Self(18);
    pub const NOTDIR: Self = Self(20);
    pub const ISDIR: Self = Self(21);
    pub const INVAL: Self = Self(22);
    pub const NOSPC: Self = Self(28);
    pub const MLINK: Self = Self(31);
    pub const NOSYS: Self = Self(38);
    pub const NOTEMPTY: Self = Self(39);
    pub const LOOP: Self = Self(40);
    pub const OPNOTSUPP: Self = Self(95);
    pub const DQUOT: Self = Self(122);
    /// Another program uses the item and does not share it.
    pub const IN_USE: Self = Self(-32);
    /// The name is not possible on Windows, or too long.
    pub const BAD_NAME: Self = Self(-123);
    /// Creating a symbolic link needs a right that the person does not have.
    pub const NO_LINK_RIGHT: Self = Self(-1314);
    /// The item has a name that is not valid Unicode, which the safe rename cannot express.
    pub const BROKEN_NAME: Self = Self(1001);
    /// Another disk is mounted in this folder.
    pub const MOUNTED: Self = Self(1002);
    /// The folder on the way is a link of a kind that cannot be copied.
    pub const STRANGE_LINK: Self = Self(1003);

    /// From the number of a Windows error.
    pub fn from_windows(code: u32) -> Self {
        match code {
            // Only a missing item or folder. A missing network or drive must not look like that.
            2 | 3 => Self::NOENT,
            5 => Self::ACCESS,
            17 => Self::XDEV,
            // 32: sharing, 33: a locked part, 303: waits for its removal, 1224: mapped in memory.
            32 | 33 | 303 | 1224 => Self::IN_USE,
            39 | 112 => Self::NOSPC,
            1 | 50 => Self::OPNOTSUPP,
            80 | 183 => Self::EXIST,
            87 => Self::INVAL,
            123 | 161 | 206 => Self::BAD_NAME,
            145 => Self::NOTEMPTY,
            267 => Self::NOTDIR,
            1142 => Self::MLINK,
            1295 | 1816 => Self::DQUOT,
            other => Self(i32::try_from(other).map_or(Self::IO.0, |code| -code)),
        }
    }

    pub fn from_io(error: &io::Error) -> Self {
        match error.raw_os_error().and_then(|code| u32::try_from(code).ok()) {
            Some(code) => Self::from_windows(code),
            None if error.kind() == io::ErrorKind::InvalidInput => Self::INVAL,
            None => Self::IO,
        }
    }
}

impl From<io::Error> for Errno {
    fn from(error: io::Error) -> Self {
        Self::from_io(&error)
    }
}

impl From<ERROR> for Errno {
    fn from(error: ERROR) -> Self {
        Self::from_windows(error.raw())
    }
}

/// The error with the number that a test wants. The numbers are those of Linux.
pub(crate) fn number_to_errno(number: i32) -> Errno {
    Errno(number)
}

pub(crate) fn describe(errno: Errno) -> String {
    let text = match errno {
        Errno::PERM | Errno::ACCESS => "permission denied",
        Errno::NOENT => "No such file or folder",
        Errno::IO => "the disk or the device reported an error",
        Errno::EXIST => "the name is already in use",
        Errno::XDEV => "the item is on another disk",
        Errno::NOTDIR => "not a folder",
        Errno::ISDIR => "it is a folder",
        Errno::INVAL => "the path is not possible here",
        Errno::NOSPC | Errno::DQUOT => "No space left on the disk",
        Errno::MLINK => "the file has too many hard links",
        Errno::NOSYS | Errno::OPNOTSUPP => "the disk does not support this",
        Errno::NOTEMPTY => "the folder is not empty",
        Errno::LOOP => "a folder on the way is a link",
        Errno::IN_USE => "another program uses the item",
        Errno::BAD_NAME => "the name is not possible on this disk, or too long",
        Errno::NO_LINK_RIGHT => {
            "Windows allows symbolic links only for administrators and in the developer mode"
        }
        Errno::BROKEN_NAME => "the name is not valid Unicode, so it cannot be renamed safely",
        Errno::MOUNTED => "another disk is mounted in this folder",
        Errno::STRANGE_LINK => "this kind of link cannot be copied",
        Errno(other) => return io::Error::from_raw_os_error(other.wrapping_neg()).to_string(),
    };
    text.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Reason;

    #[test]
    fn errors_of_windows_have_the_right_meaning() {
        let reason = |code| Reason::from(Errno::from_windows(code));
        assert_eq!(reason(5), Reason::Permission);
        assert_eq!(reason(2), Reason::NotFound);
        assert_eq!(reason(3), Reason::NotFound);
        assert_eq!(reason(80), Reason::Exists);
        assert_eq!(reason(183), Reason::Exists);
        assert_eq!(reason(145), Reason::NotEmpty);
        assert_eq!(reason(17), Reason::OtherDisk);
        assert_eq!(reason(112), Reason::Full);
        assert!(matches!(reason(32), Reason::System(text) if text.contains("another program")));
        // A network that is gone is not a missing item.
        assert!(matches!(reason(53), Reason::System(_)));
        assert!(matches!(reason(19), Reason::System(_)));
    }
}
