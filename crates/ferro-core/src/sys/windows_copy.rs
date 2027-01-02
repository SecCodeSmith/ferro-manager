//! Copying the content and the details of one item on Windows.

use std::ffi::OsStr;
use std::fs::{self, File, FileTimes, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::fs::{FileExt, FileTimesExt, symlink_dir, symlink_file};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::windows::{
    Dir, Errno, Handle, KEPT_ATTRIBUTES, SHARE_ALL, WRITE_ATTRIBUTES, is_folder_link,
    is_mounted_disk, open_itself, read_attributes, read_ident, remove_temporary_at, set_attributes,
};
use crate::copy::{CHUNK, FLUSH_EVERY, Note};
use crate::fsx::{Io, Probe};

/// Windows writes here that a file came from the internet, and asks before it starts such a file.
/// A copy must not lose this warning.
const DOWNLOAD_MARK: &str = "Zone.Identifier";
const DOWNLOAD_MARK_LIMIT: u64 = 64 << 10;

const ATTRIBUTE_ENCRYPTED: u32 = 0x4000;

/// Copies `size` bytes. `tick` runs between chunks and can stop the copy.
pub(crate) fn copy_content<E: From<Errno>>(
    probe: &Probe,
    path: &Path,
    source: &Handle,
    target: &Handle,
    size: u64,
    mut tick: impl FnMut(u64) -> Result<(), E>,
) -> Result<(), E> {
    let mut at = 0;
    let mut unflushed = 0;
    let mut buffer = vec![0; CHUNK];
    while at < size {
        probe.hit("copy.chunk", path)?;
        let want = usize::try_from(size - at).unwrap_or(CHUNK).min(CHUNK);
        let done = fill_buffer(source, &mut buffer[..want], at)?;
        if done == 0 {
            break; // the source became shorter; the caller compares it and reports
        }
        write_all(target, &buffer[..done], at)?;
        at += done as u64;
        unflushed += done as u64;
        if unflushed >= FLUSH_EVERY {
            target.file.sync_data().map_err(Errno::from)?;
            unflushed = 0;
        }
        tick(done as u64)?;
    }
    target.file.set_len(size).map_err(Errno::from)?;
    Ok(())
}

fn write_all(target: &Handle, mut data: &[u8], mut at: u64) -> Io<()> {
    while !data.is_empty() {
        let done = target.file.seek_write(data, at)?;
        if done == 0 {
            return Err(Errno::IO);
        }
        data = &data[done..];
        at += done as u64;
    }
    Ok(())
}

/// Windows has no safe way for this, so the comparison can read from memory.
pub(crate) fn forget_cached_content(_file: &Handle) {}

/// Windows begins when it wants.
pub(crate) fn start_writing(_file: &Handle) {}

/// Reads until the buffer is full or the file ends.
pub(crate) fn fill_buffer(handle: &Handle, buffer: &mut [u8], at: u64) -> Io<usize> {
    let mut done = 0;
    while done < buffer.len() {
        match handle.file.seek_read(&mut buffer[done..], at + done as u64)? {
            0 => break,
            n => done += n,
        }
    }
    Ok(done)
}

/// Gives `target` the details of `source`, and lists what could not be kept.
pub(crate) fn copy_details(
    probe: &Probe,
    path: &Path,
    source: &Handle,
    target: &Handle,
    moving: bool,
) -> Io<Vec<Note>> {
    let mut notes = Vec::new();
    let mut lost = Vec::new();
    let from = read_ident(source)?;
    let attributes = read_attributes(source)?;

    let marked =
        probe.hit("details.attribute", path).and_then(|()| copy_download_mark(source, target));
    if marked.is_err() {
        lost.push(DOWNLOAD_MARK.to_string());
    }
    if attributes & ATTRIBUTE_ENCRYPTED != 0 && read_attributes(target)? & ATTRIBUTE_ENCRYPTED == 0
    {
        lost.push("encryption".to_string());
    }
    if !lost.is_empty() {
        notes.push(Note::Attributes(lost));
    }

    let mut times = FileTimes::new().set_modified(to_time((from.mtime_s, from.mtime_ns)));
    if moving && let Ok(created) = source.file.metadata()?.created() {
        times = times.set_created(created);
    }
    let _ = target.file.set_times(times);
    let _ = keep_attributes(target, attributes);

    if (read_attributes(target)? ^ attributes) & KEPT_ATTRIBUTES != 0 {
        notes.push(Note::Permissions);
    }
    if (read_ident(target)?.mtime_s - from.mtime_s).abs() > 2 {
        notes.push(Note::Time);
    }
    Ok(notes)
}

/// Sets read-only, hidden and system like `wanted`, and leaves the other attributes.
fn keep_attributes(target: &Handle, wanted: u32) -> Io<()> {
    let now = read_attributes(target)?;
    if (now ^ wanted) & KEPT_ATTRIBUTES == 0 {
        return Ok(());
    }
    set_attributes(&target.path, now & !KEPT_ATTRIBUTES | wanted & KEPT_ATTRIBUTES)
}

fn to_time((seconds, nanos): (i64, i64)) -> SystemTime {
    let whole = Duration::from_secs(seconds.unsigned_abs());
    let whole = if seconds < 0 { UNIX_EPOCH - whole } else { UNIX_EPOCH + whole };
    whole + Duration::from_nanos(nanos.unsigned_abs())
}

fn download_mark_of(handle: &Handle) -> PathBuf {
    let mut path = handle.path.as_os_str().to_os_string();
    path.push(format!(":{DOWNLOAD_MARK}"));
    path.into()
}

/// Copies the mark of a downloaded file. Most files have none. Windows has no safe function that
/// lists other hidden parts of a file, so only this known one is copied.
fn copy_download_mark(source: &Handle, target: &Handle) -> Io<()> {
    let mark = match File::open(download_mark_of(source)).map_err(Errno::from) {
        Ok(mark) => mark,
        // The second answer comes from disks that have no hidden parts.
        Err(Errno::NOENT | Errno::BAD_NAME | Errno::INVAL | Errno::OPNOTSUPP) => return Ok(()),
        Err(e) => return Err(e),
    };
    let mut text = Vec::new();
    mark.take(DOWNLOAD_MARK_LIMIT).read_to_end(&mut text)?;
    let mut options = OpenOptions::new();
    let mut copy =
        options.write(true).create(true).truncate(true).open(download_mark_of(target))?;
    copy.write_all(&text)?;
    Ok(copy.sync_all()?)
}

/// Copies a link or a junction as what it is, with its time.
pub(crate) fn copy_link(
    from: &Dir,
    name: &OsStr,
    to: &Dir,
    new_name: &OsStr,
    mtime: (i64, i64),
) -> Io<()> {
    let (source, target) = (from.path_of(name)?, to.path_of(new_name)?);
    if is_mounted_disk(&source) {
        return Err(Errno::MOUNTED);
    }
    let text = fs::read_link(&source).map_err(|e| match e.raw_os_error() {
        Some(_) => Errno::from(e),
        None => Errno::STRANGE_LINK,
    })?;
    if fs::symlink_metadata(&target).is_ok() {
        return Err(Errno::EXIST);
    }
    create_link(&source, &text, &target)?;
    if !fs::read_link(&target).is_ok_and(|copied| copied == text) {
        let _ = remove_temporary_at(to, new_name);
        return Err(Errno::STRANGE_LINK);
    }
    if let Ok(link) = open_itself(&target, WRITE_ATTRIBUTES, SHARE_ALL) {
        let _ = link.set_times(FileTimes::new().set_modified(to_time(mtime)));
    }
    Ok(())
}

fn create_link(source: &Path, text: &Path, target: &Path) -> Io<()> {
    let is_folder = is_folder_link(source)?;
    if is_folder && is_junction(source)? {
        return junction::create(text, target).map_err(|e| {
            // It creates an empty folder first. This never removes anything with content.
            let _ = fs::remove_dir(target);
            Errno::from(e)
        });
    }
    let created = if is_folder { symlink_dir(text, target) } else { symlink_file(text, target) };
    Ok(created?)
}

fn is_junction(path: &Path) -> Io<bool> {
    match junction::get_target(path) {
        Ok(_) => Ok(true),
        Err(e) if e.raw_os_error().is_none() => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Sets the attributes and time of a folder that was created again.
pub(crate) fn set_folder_details(target: &Handle, mode: u32, mtime: (i64, i64)) {
    let _ = target.file.set_times(FileTimes::new().set_modified(to_time(mtime)));
    let _ = keep_attributes(target, mode);
}
