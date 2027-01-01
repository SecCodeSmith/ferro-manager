//! The private folders of unpacked archives: creating them, and removing them for certain.

use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::{registry, system};

const LOCK: &str = "lock";

pub(super) fn home(state: &Path) -> PathBuf {
    state.join("archives")
}

/// Keeps other Ferros from creating a folder, or from looking for free ones, at the same time.
fn wait_for_turn(home: &Path) -> std::io::Result<File> {
    let gate = File::create(home.join(LOCK))?;
    // Some network folders have no locks. They only lose this protection.
    let _ = gate.lock();
    Ok(gate)
}

/// A folder for one archive. It is removed again if nobody takes the lock.
pub(super) struct Draft {
    home: PathBuf,
    pub folder: PathBuf,
    pub lock: Option<File>,
}

impl Draft {
    pub fn new(home: &Path) -> std::io::Result<Self> {
        system::create_private_folder(home)?;
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let folder = home.join(format!("{:x}-{:x}", now.as_nanos(), std::process::id()));
        registry().at_work.push(home.into());
        let mut draft = Self { home: home.into(), folder, lock: None };
        let _turn = wait_for_turn(home)?;
        system::create_private_folder(&draft.folder)?;
        let lock = File::create(draft.folder.join(LOCK))?;
        let _ = lock.try_lock();
        draft.lock = Some(lock);
        Ok(draft)
    }
}

impl Drop for Draft {
    fn drop(&mut self) {
        if let Some(lock) = self.lock.take() {
            drop(lock);
            remove(&self.folder);
        }
        let at_work = &mut registry().at_work;
        if let Some(index) = at_work.iter().position(|home| *home == self.home) {
            at_work.swap_remove(index);
        }
    }
}

/// Makes everything in an unpacked folder harmless and readable. It never follows a link.
pub(super) fn tidy(root: &Path, is_stopped: &dyn Fn() -> bool) {
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        if let Ok(meta) = folder.symlink_metadata() {
            system::tidy_item(&folder, &meta);
        }
        for item in fs::read_dir(&folder).into_iter().flatten().flatten() {
            match item.metadata() {
                _ if is_stopped() => return,
                Ok(meta) if meta.is_dir() => folders.push(item.path()),
                Ok(meta) => system::tidy_item(&item.path(), &meta),
                Err(_) => {}
            }
        }
    }
}

/// `remove_dir_all` removes links and never what they lead to.
fn remove(folder: &Path) {
    if fs::remove_dir_all(folder).is_err() && folder.exists() {
        // A folder of the archive can forbid changes.
        tidy(folder, &|| false);
        // What is still left is removed at the next start.
        let _ = fs::remove_dir_all(folder);
    }
}

/// Stops unpacking and removes everything that this Ferro unpacked.
pub fn close(state: &Path) {
    let home = home(state);
    registry().closing.push(home.clone());
    while registry().at_work.contains(&home) {
        std::thread::sleep(Duration::from_millis(5));
    }
    let mine: Vec<_> =
        registry().opened.extract_if(.., |opened| opened.folder.starts_with(&home)).collect();
    for opened in mine {
        drop(opened.lock);
        remove(&opened.folder);
    }
}

/// Removes on another thread what a crash left behind.
pub fn remove_leftovers(state: &Path) {
    let home = home(state);
    if home.is_dir() {
        std::thread::spawn(move || remove_unused(&home));
    }
}

pub(super) fn remove_unused(home: &Path) {
    let Ok(turn) = wait_for_turn(home) else { return };
    let items = fs::read_dir(home).into_iter().flatten().flatten();
    let folders = items.filter(|item| item.file_type().is_ok_and(|kind| kind.is_dir()));
    let unused: Vec<_> = folders
        .filter_map(|folder| {
            let path = folder.path();
            match File::open(path.join(LOCK)) {
                Ok(lock) => match lock.try_lock() {
                    Ok(()) => Some((path, Some(lock))),
                    // Another Ferro has it open, or there is no way to know.
                    Err(TryLockError::WouldBlock | TryLockError::Error(_)) => None,
                },
                // Removing it was interrupted.
                Err(e) => (e.kind() == std::io::ErrorKind::NotFound).then_some((path, None)),
            }
        })
        .collect();
    // Another Ferro can go on while this takes its time.
    drop(turn);
    for (folder, lock) in unused {
        remove(&folder);
        drop(lock);
    }
}
