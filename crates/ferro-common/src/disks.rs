//! The drives of Windows, for the lists of places.

use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::time::Duration;

use winsafe::{GetDriveType, GetLogicalDrives, GetVolumeInformation, co};

/// A disk that sleeps or is broken must not hold up the list.
const LONGEST_WAIT: Duration = Duration::from_millis(500);

/// A name for people like `Windows (C:)`, and the folder, for every drive.
pub fn list_disks() -> Vec<(String, PathBuf)> {
    let drives = GetLogicalDrives();
    let letters = (0..26u8).filter(|index| drives & (1 << index) != 0).map(|i| (b'A' + i) as char);
    letters.filter_map(describe_disk).collect()
}

fn describe_disk(letter: char) -> Option<(String, PathBuf)> {
    let root = format!("{letter}:\\");
    // This never waits for the disk itself. Only a built-in one is asked for its name, because a
    // network can be away, and Windows can ask for a disk in an empty drive.
    let name = match GetDriveType(Some(&root)) {
        co::DRIVE::NO_ROOT_DIR => return None,
        co::DRIVE::FIXED => read_label(root.clone()),
        co::DRIVE::REMOVABLE => Some("Removable disk".into()),
        co::DRIVE::REMOTE => Some("Network".into()),
        co::DRIVE::CDROM => Some("CD or DVD".into()),
        _ => None,
    };
    let name = name.map_or_else(|| format!("{letter}:"), |name| format!("{name} ({letter}:)"));
    Some((name, root.into()))
}

fn read_label(root: String) -> Option<String> {
    let (send, label) = channel();
    std::thread::spawn(move || {
        let mut name = String::new();
        let read = GetVolumeInformation(Some(&root), Some(&mut name), None, None, None, None);
        // Nobody listens any more if it took too long.
        let _ = send.send(read.is_ok().then_some(name));
    });
    label.recv_timeout(LONGEST_WAIT).ok().flatten().filter(|name| !name.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disks() {
        let disks = list_disks();
        let system = disks.iter().find(|(_, path)| path.as_os_str() == "C:\\");
        assert!(system.is_some_and(|(name, _)| name.contains("C:")), "{disks:?}");
    }
}
