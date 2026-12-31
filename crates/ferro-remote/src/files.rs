//! Writing small private files, such as keys and settings.

use std::fs::{DirBuilder, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use crate::error::Error;

/// A name that nobody else uses.
pub(crate) fn random_name(end: &str) -> Result<String, Error> {
    let mut bytes = [0; 8];
    getrandom::fill(&mut bytes).map_err(|e| Error::Invalid(e.to_string()))?;
    Ok(format!(".ferro-{:016x}.{end}", u64::from_ne_bytes(bytes)))
}

/// Creates a folder that only its owner can open.
pub(crate) fn create_private_folder(path: &Path) -> Result<(), Error> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(|e| Error::from_file_error(path, e))
}

/// Writes a new file with the given permissions. An existing file is never touched.
pub(crate) fn create_private_file(path: &Path, content: &[u8], mode: u32) -> Result<(), Error> {
    let result = OpenOptions::new().write(true).create_new(true).mode(mode).open(path);
    let mut file = result.map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => Error::Exists(path.display().to_string()),
        _ => Error::from_file_error(path, e),
    })?;
    if let Err(e) = file.write_all(content).and_then(|()| file.sync_all()) {
        // The unfinished file is ours, because it was created just now.
        let _ = std::fs::remove_file(path);
        return Err(Error::from_file_error(path, e));
    }
    Ok(())
}

/// Replaces a file in one step. After a crash either the old or the new content is there.
pub(crate) fn replace_file(path: &Path, content: &[u8], mode: u32) -> Result<(), Error> {
    // A link stays a link, and the file behind it is replaced.
    let path: PathBuf = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let folder = path.parent().unwrap_or(Path::new("/"));
    let part = folder.join(random_name("part")?);
    create_private_file(&part, content, mode)?;
    if let Err(e) = std::fs::rename(&part, &path) {
        let _ = std::fs::remove_file(&part);
        return Err(Error::from_file_error(path, e));
    }
    File::open(folder)
        .and_then(|folder| folder.sync_all())
        .map_err(|e| Error::from_file_error(folder, e))
}
