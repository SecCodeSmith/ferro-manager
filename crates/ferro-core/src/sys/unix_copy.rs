//! Copying the content and the details of one item on Linux.

use std::ffi::OsStr;
use std::path::Path;

use rustix::fs::{
    Advice, AtFlags, Gid, Mode, SeekFrom, Timespec, Timestamps, Uid, XattrFlags, copy_file_range,
    fadvise, fchmod, fchown, fdatasync, fgetxattr, flistxattr, fremovexattr, fsetxattr, fstat,
    ftruncate, futimens, readlinkat, seek, symlinkat, utimensat,
};
use rustix::io::{Errno, pread, pwrite};

use super::{Dir, Handle};
use crate::copy::{CHUNK, FLUSH_EVERY, Note};
use crate::fsx::{Io, Probe};

/// Copies `size` bytes. Empty regions stay empty. `tick` runs between chunks and can stop the copy.
pub(crate) fn copy_content<E: From<Errno>>(
    probe: &Probe,
    path: &Path,
    source: &Handle,
    target: &Handle,
    size: u64,
    mut tick: impl FnMut(u64) -> Result<(), E>,
) -> Result<(), E> {
    let mut at = 0;
    let mut in_kernel = true;
    let mut unflushed = 0;
    let mut buffer = Vec::new();
    while at < size {
        let start = match seek(source, SeekFrom::Data(at)) {
            Ok(start) => start,
            Err(Errno::NXIO) => break,
            Err(_) => at,
        };
        let end = match seek(source, SeekFrom::Hole(start)) {
            Ok(end) if end > start => end.min(size),
            _ => size,
        };
        tick(start.min(size) - at)?;
        at = start;
        while at < end {
            probe.hit("copy.chunk", path)?;
            let want = usize::try_from(end - at).unwrap_or(CHUNK).min(CHUNK);
            let mut done = 0;
            if in_kernel {
                let (mut from, mut to) = (at, at);
                match copy_file_range(source, Some(&mut from), target, Some(&mut to), want) {
                    // Some virtual files report nothing here, so reading decides.
                    Ok(0) => in_kernel = false,
                    Ok(n) => done = n,
                    Err(Errno::NOSPC | Errno::DQUOT) => return Err(Errno::NOSPC.into()),
                    Err(Errno::INTR) => continue,
                    Err(_) => in_kernel = false,
                }
            }
            if !in_kernel {
                buffer.resize(CHUNK, 0);
                done = match pread(source, &mut buffer[..want], at) {
                    Err(Errno::INTR) => continue,
                    other => other?,
                };
                if done == 0 {
                    break; // the source became shorter; the caller compares it and reports
                }
                write_all(target, &buffer[..done], at)?;
            }
            at += done as u64;
            unflushed += done as u64;
            if unflushed >= FLUSH_EVERY {
                fdatasync(target)?;
                unflushed = 0;
            }
            tick(done as u64)?;
        }
        if at < end {
            break;
        }
    }
    ftruncate(target, size)?;
    Ok(())
}

pub(super) fn write_all(target: &Handle, mut data: &[u8], mut at: u64) -> Io<()> {
    while !data.is_empty() {
        match pwrite(target, data, at) {
            Ok(0) => return Err(Errno::IO),
            Ok(n) => {
                data = &data[n..];
                at += n as u64;
            }
            Err(Errno::INTR) => {}
            Err(Errno::DQUOT) => return Err(Errno::NOSPC),
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Lets the kernel forget the content, so that the next read comes from storage where possible.
pub(crate) fn forget_cached_content(file: &Handle) {
    let _ = fadvise(file, 0, None, Advice::DontNeed);
}

/// Asks the kernel to begin with the writing now, so that a later flush waits less.
pub(crate) fn start_writing(file: &Handle) {
    forget_cached_content(file);
}

/// Reads until the buffer is full or the file ends.
pub(crate) fn fill_buffer(fd: &Handle, buffer: &mut [u8], at: u64) -> Io<usize> {
    let mut done = 0;
    while done < buffer.len() {
        match pread(fd, &mut buffer[done..], at + done as u64) {
            Ok(0) => break,
            Ok(n) => done += n,
            Err(Errno::INTR) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(done)
}

const ACL: &str = "system.posix_acl_access";

/// Gives `target` the details of `source`, and lists what could not be kept.
pub(crate) fn copy_details(
    probe: &Probe,
    path: &Path,
    source: &Handle,
    target: &Handle,
    keep_owner: bool,
) -> Io<Vec<Note>> {
    let mut notes = Vec::new();
    let from = fstat(source)?;
    let to = fstat(target)?;
    let set_id = from.st_mode & 0o6000 != 0;

    let mut owner_kept = (from.st_uid, from.st_gid) == (to.st_uid, to.st_gid);
    if !owner_kept && (keep_owner || set_id) {
        owner_kept = probe.hit("details.owner", path).is_ok()
            && fchown(target, Some(Uid::from_raw(from.st_uid)), Some(Gid::from_raw(from.st_gid)))
                .is_ok();
        if !owner_kept && keep_owner {
            notes.push(Note::Owner);
        }
    }

    // A folder's default access list must not widen the copy's permissions.
    let _ = fremovexattr(target, ACL);
    let mut lost = Vec::new();
    for name in list_attribute_names(source)? {
        let copied = probe
            .hit("details.attribute", path)
            .and_then(|()| read_attribute(source, &name))
            .and_then(|value| fsetxattr(target, name.as_str(), &value, XattrFlags::empty()));
        // The security label belongs to the place, not to the file.
        if copied.is_err() && name != "security.selinux" {
            if name.starts_with("system.posix_acl") {
                notes.push(Note::AccessList);
            } else {
                lost.push(name);
            }
        }
    }
    if !lost.is_empty() {
        notes.push(Note::Attributes(lost));
    }

    let mut mode = from.st_mode & 0o7777;
    if set_id && !owner_kept {
        mode &= !0o6000;
        notes.push(Note::SetId);
    }
    let _ = fchmod(target, Mode::from_raw_mode(mode));
    let _ = futimens(target, &set_times(from.st_mtime as i64, from.st_mtime_nsec as i64));

    let now = fstat(target)?;
    if now.st_mode & 0o7777 != mode {
        notes.push(Note::Permissions);
    }
    if (now.st_mtime as i64 - from.st_mtime as i64).abs() > 2 {
        notes.push(Note::Time);
    }
    Ok(notes)
}

fn set_times(seconds: i64, nanos: i64) -> Timestamps {
    let time = Timespec { tv_sec: seconds, tv_nsec: nanos as _ };
    Timestamps { last_access: time, last_modification: time }
}

fn list_attribute_names(fd: &Handle) -> Io<Vec<String>> {
    let mut buffer = vec![0u8; 64 << 10];
    let length = match flistxattr(fd, &mut buffer[..]) {
        Ok(length) => length,
        Err(Errno::OPNOTSUPP) => 0,
        Err(e) => return Err(e),
    };
    Ok(buffer[..length]
        .split(|b| *b == 0)
        .filter(|name| !name.is_empty())
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect())
}

fn read_attribute(fd: &Handle, name: &str) -> Io<Vec<u8>> {
    let mut buffer = vec![0u8; 64 << 10];
    let length = fgetxattr(fd, name, &mut buffer[..])?;
    buffer.truncate(length);
    Ok(buffer)
}

/// Copies a symbolic link as a link, with its time.
pub(crate) fn copy_link(
    from: &Dir,
    name: &OsStr,
    to: &Dir,
    new_name: &OsStr,
    mtime: (i64, i64),
) -> Io<()> {
    let text = readlinkat(from, name, Vec::new())?;
    symlinkat(&text, to, new_name)?;
    let _ = utimensat(to, new_name, &set_times(mtime.0, mtime.1), AtFlags::SYMLINK_NOFOLLOW);
    Ok(())
}

/// Sets the permissions and time of a folder that was created again.
pub(crate) fn set_folder_details(target: &Handle, mode: u32, mtime: (i64, i64)) {
    let _ = fchmod(target, Mode::from_raw_mode(mode & 0o7777));
    let _ = futimens(target, &set_times(mtime.0, mtime.1));
}
