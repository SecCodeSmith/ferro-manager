//! Test helpers for Windows.

use std::ffi::{OsStr, OsString};
use std::fs::{self, Metadata};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{MetadataExt, symlink_dir, symlink_file};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::sync::OnceLock;
use std::time::Duration;

use tempfile::TempDir;
use winapi_util::{Handle, file::information};
use winsafe::{HPROCESS, co};

const KILLED: u32 = 77;

/// The real path in the normal form, as the engine reports it.
pub fn real_path(path: &Path) -> PathBuf {
    let real = path.canonicalize().expect("real path").into_os_string();
    let real = real.into_string().expect("text");
    real.strip_prefix(r"\\?\").unwrap_or(&real).into()
}

/// A new folder on another disk that has a Recycle Bin. `FERRO_TEST_OTHER_DIR` selects one.
pub fn other_disk() -> Option<TempDir> {
    if let Some(base) = std::env::var_os("FERRO_TEST_OTHER_DIR") {
        return Some(tempfile::tempdir_in(base).expect("other disk"));
    }
    let own = real_path(&std::env::temp_dir());
    let drives = ('A'..='Z').map(|letter| PathBuf::from(format!("{letter}:\\")));
    drives
        .filter(|drive| !own.starts_with(drive))
        .filter(|drive| winsafe::GetDriveType(drive.to_str()) == co::DRIVE::FIXED)
        .filter(|drive| drive.join("$Recycle.Bin").exists())
        .find_map(|drive| tempfile::tempdir_in(drive).ok())
}

pub fn is_same_disk(a: &Path, b: &Path) -> bool {
    let disk = |path: &Path| {
        let handle = Handle::from_path_any(path).expect("open");
        information(handle).expect("information").volume_serial_number()
    };
    disk(a) == disk(b)
}

/// The number that an item keeps when it is renamed.
pub fn item_number(path: &Path) -> u64 {
    information(Handle::from_path_any(path).expect("open")).expect("information").file_index()
}

/// Read-only, hidden, system, folder and link.
pub fn details(meta: &Metadata) -> u32 {
    meta.file_attributes() & (0x1 | 0x2 | 0x4 | 0x10 | 0x400)
}

pub fn set_unusual_details(file: &Path, folder: &Path) {
    set_attributes(file, &[co::FILE_ATTRIBUTE::READONLY]);
    set_attributes(folder, &[co::FILE_ATTRIBUTE::HIDDEN]);
}

pub fn set_attributes(path: &Path, attributes: &[co::FILE_ATTRIBUTE]) {
    let all = attributes.iter().copied().reduce(|a, b| a | b);
    let all = all.unwrap_or(co::FILE_ATTRIBUTE::NORMAL);
    winsafe::SetFileAttributes(path.to_str().expect("text"), all).expect("attributes");
}

/// Wine is a stand-in for Windows with a few differences.
pub fn is_wine() -> bool {
    Path::new(r"C:\windows\system32\winecfg.exe").exists()
}

/// Whether links can be made here. Wine cannot. On the build server of GitHub they must work, so
/// that no test is left out without anybody seeing it.
pub fn has_links() -> bool {
    static ANSWER: OnceLock<bool> = OnceLock::new();
    *ANSWER.get_or_init(|| {
        let dir = super::temp_dir();
        let (goal, link) = (dir.path().join("goal"), dir.path().join("link"));
        fs::create_dir(&goal).expect("goal");
        let works = link_folder(&goal, &link).is_ok() && fs::read_link(&link).is_ok();
        assert!(works || std::env::var_os("GITHUB_ACTIONS").is_none(), "links must work here");
        if !works {
            eprintln!("skipped: no links here");
        }
        works
    })
}

pub fn link_file(target: impl AsRef<Path>, link: impl AsRef<Path>) -> io::Result<()> {
    symlink_file(target, link)
}

pub fn link_folder(target: impl AsRef<Path>, link: impl AsRef<Path>) -> io::Result<()> {
    symlink_dir(target, link)
}

/// Needs no special right, other than a symbolic link.
pub fn make_junction(target: impl AsRef<Path>, link: impl AsRef<Path>) -> io::Result<()> {
    junction::create(target, link)
}

/// A name that is not valid Unicode: half of a pair.
pub fn odd_name(start: &str, end: &str) -> OsString {
    let units = start.encode_utf16().chain([0xD800]).chain(end.encode_utf16());
    OsString::from_wide(&units.collect::<Vec<u16>>())
}

/// The information file of an item in the trash.
pub fn info_of(stored: &Path) -> PathBuf {
    let name = stored.file_name().and_then(OsStr::to_str).expect("name");
    stored.with_file_name(name.replacen("$R", "$I", 1))
}

/// All information files in a home trash.
pub fn infos_in(trash: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(trash).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).filter(|path| is_info(path)).collect()
}

pub fn is_info(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("$I"))
}

/// Ends this process at once, without any cleaning.
pub fn kill_self() {
    let _ = HPROCESS::GetCurrentProcess().TerminateProcess(KILLED);
    std::thread::sleep(Duration::from_secs(10));
}

/// `Child::kill` ends a process with 1.
pub fn is_killed(status: ExitStatus) -> bool {
    status.code() == Some(KILLED as i32) || status.code() == Some(1)
}

/// The permissions come from the profile of the person, so there is nothing to compare.
pub fn is_private(_path: &Path) -> bool {
    true
}

/// Denies a right to everybody. `None` if that has no effect, as in Wine.
fn deny(path: &Path, right: &str, works: impl Fn() -> bool) -> Option<()> {
    let right = format!("*S-1-1-0:{right}");
    let _ = Command::new("icacls").arg(path).args(["/deny", &right]).output();
    let works = works();
    assert!(works || std::env::var_os("GITHUB_ACTIONS").is_none(), "rights must work here");
    if !works {
        eprintln!("skipped: rights have no effect here");
    }
    works.then_some(())
}

/// Takes away the right to read a file.
pub fn forbid_reading(file: &Path) -> Option<()> {
    deny(file, "(RD)", || fs::read(file).is_err())
}

/// Takes away the right to add items to a folder.
pub fn forbid_adding(folder: &Path) -> Option<()> {
    let probe = folder.join("probe");
    deny(folder, "(WD,AD)", || match fs::write(&probe, "") {
        Ok(()) => {
            fs::remove_file(&probe).expect("remove");
            false
        }
        Err(_) => true,
    })
}
