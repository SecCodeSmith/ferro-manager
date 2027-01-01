//! Copying the content and the details of one item. The steps themselves are in [`crate::sys`].

use std::fmt;

pub(crate) use crate::sys::copy::{copy_content, copy_details, copy_link, set_folder_details};
use crate::sys::{self, Errno, Handle};

pub(crate) const CHUNK: usize = 1 << 20;
/// Progress and cancel wait for a flush. Small ones keep that short on slow disks too, and cost
/// about 3 percent on fast ones.
pub(crate) const FLUSH_EVERY: u64 = 8 << 20;

/// A file detail that the target could not keep, or something the user should know about a copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// These extended attributes were lost. On Windows these are parts next to the content, such
    /// as the mark of a download.
    Attributes(Vec<String>),
    /// The access control list was lost.
    AccessList,
    /// The permissions are not the same.
    Permissions,
    /// The set-user-ID or set-group-ID permission was removed, because the owner differs.
    SetId,
    /// The owner is not the same after a move.
    Owner,
    /// The modification time is not the same.
    Time,
    /// The source has several hard links; the copy is a separate file.
    HardLink,
}

impl fmt::Display for Note {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Attributes(names) => write!(f, "extended attributes lost: {}", names.join(", ")),
            Self::AccessList => f.write_str("access control list lost"),
            Self::Permissions => f.write_str("permissions could not be kept"),
            Self::SetId => f.write_str("set-user-ID removed because the owner differs"),
            Self::Owner => f.write_str("owner could not be kept"),
            Self::Time => f.write_str("modification time could not be kept"),
            Self::HardLink => f.write_str("hard link copied as a separate file"),
        }
    }
}

/// Reads both files again and compares every byte. This is stricter than comparing checksums and
/// needs no extra code. The target is read from storage where the kernel allows it.
pub(crate) fn has_same_content<E: From<Errno>>(
    a: &Handle,
    b: &Handle,
    size: u64,
    mut tick: impl FnMut() -> Result<(), E>,
) -> Result<bool, E> {
    sys::copy::forget_cached_content(b);
    let (mut x, mut y) = (vec![0; CHUNK], vec![0; CHUNK]);
    let mut at = 0;
    loop {
        let n = sys::copy::fill_buffer(a, &mut x, at)?;
        let m = sys::copy::fill_buffer(b, &mut y, at)?;
        if n != m || x[..n] != y[..m] {
            return Ok(false);
        }
        if n == 0 {
            return Ok(at == size);
        }
        at += n as u64;
        tick()?;
    }
}
