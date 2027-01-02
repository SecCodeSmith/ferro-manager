//! Opening archives like folders. A program of the system unpacks an archive into a private
//! folder, the panel shows that folder, and the person sees the path of the archive.

mod disposal;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use ferro_remote::Place;

#[cfg(unix)]
use unix as system;
#[cfg(windows)]
use windows as system;

use super::{Form, Next, Watch, Work};
use crate::ask::Look;
use crate::{format, shell, sys};
use disposal::{Draft, tidy};
pub use disposal::{close, remove_leftovers};

pub const ONLY_READ: &str = "An archive can only be read. Copy files out of it first.";
const ONLY_A_COPY: &str =
    "This is a copy from the archive. Changes to it are lost when Ferro closes.";
pub const LEADS_OUT: &str = "This link leads out of the archive, so Ferro does not open it.";
const COPY_HERE_FIRST: &str = "Copy the archive to this computer first (F5), then open it.";

/// Unpacking stops when less is free, so that an archive cannot fill the disk.
const LEAST_FREE: u64 = 200 << 20;

/// An archive that is unpacked.
struct Opened {
    /// The private folder with everything, also the lock.
    folder: PathBuf,
    /// The part of it that the panel shows. It has the name of the archive.
    root: PathBuf,
    archive: PathBuf,
    stamp: Stamp,
    complete: bool,
    /// Tells other Ferros that the folder is in use.
    lock: Option<File>,
}

/// The size and the time of an archive, to notice changes.
type Stamp = (u64, Option<SystemTime>);

struct Registry {
    opened: Vec<Opened>,
    /// Folders where something is being unpacked now, and where nothing may be unpacked any more.
    at_work: Vec<PathBuf>,
    closing: Vec<PathBuf>,
}

impl Registry {
    /// The archive that holds this path, and the path inside.
    fn find<'a>(&self, path: &'a Path) -> Option<(&Opened, &'a Path)> {
        self.opened.iter().find_map(|opened| Some((opened, path.strip_prefix(&opened.root).ok()?)))
    }
}

static REGISTRY: Mutex<Registry> =
    Mutex::new(Registry { opened: Vec::new(), at_work: Vec::new(), closing: Vec::new() });

fn registry() -> MutexGuard<'static, Registry> {
    REGISTRY.lock().unwrap_or_else(PoisonError::into_inner)
}

// ----- Paths for people -----

/// An empty rest would add a separator.
fn join(folder: &Path, rest: &Path) -> PathBuf {
    if rest.as_os_str().is_empty() { folder.into() } else { folder.join(rest) }
}

/// The path that the person knows: the one of the archive, and not of the private folder.
pub fn shown_path(path: &Path) -> PathBuf {
    let (registry, mut shown) = (registry(), path.to_path_buf());
    // An archive can be in another one.
    while let Some((opened, rest)) = registry.find(&shown) {
        shown = join(&opened.archive, rest);
    }
    shown
}

/// Where the content of a shown path really is.
pub fn real_path(shown: &Path) -> PathBuf {
    let (registry, mut path) = (registry(), shown.to_path_buf());
    // The last one is the newest version of a changed archive.
    while let Some((opened, rest)) =
        registry.opened.iter().rev().find_map(|opened| {
            Some((opened, path.strip_prefix(&opened.archive).ok()?.to_path_buf()))
        })
    {
        path = join(&opened.root, &rest);
    }
    path
}

/// The folder that `cd` means, also in an archive and out of it.
pub fn resolve_folder(text: &str, here: &Place, home: &Path) -> PathBuf {
    if here.is_local() {
        real_path(&shell::resolve_folder(text, &shown_path(&here.path), home))
    } else {
        shell::resolve_folder(text, &here.path, home)
    }
}

/// The item that a folder stands for: the archive at the top of one, or else the folder itself.
pub fn item_of(folder: &Place) -> Place {
    match registry().find(&folder.path) {
        Some((opened, rest)) if folder.is_local() && rest.as_os_str().is_empty() => {
            Place::local(&opened.archive)
        }
        _ => folder.clone(),
    }
}

/// The folder with the archive, or the folder itself outside of archives.
pub fn folder_outside(path: PathBuf) -> PathBuf {
    let (registry, mut path) = (registry(), path);
    while let Some((opened, _)) = registry.find(&path) {
        path = opened.archive.parent().unwrap_or(&opened.archive).to_path_buf();
    }
    path
}

pub fn is_inside(place: &Place) -> bool {
    place.is_local() && registry().find(&place.path).is_some()
}

/// Whether this path in an archive is really somewhere else, because of a link.
pub fn leads_out(path: &Path) -> bool {
    let Some(root) = registry().find(path).map(|(opened, _)| opened.root.clone()) else {
        return false;
    };
    match (path.canonicalize(), root.canonicalize()) {
        (Ok(path), Ok(root)) => !path.starts_with(root),
        _ => false,
    }
}

/// What to say when a program of the desktop is to open this file, and whether it may.
pub fn check_file(path: &Path) -> Option<(&'static str, bool)> {
    registry().find(path)?;
    Some(if leads_out(path) { (LEADS_OUT, false) } else { (ONLY_A_COPY, true) })
}

/// Whether a command would change an archive. `here` is the active panel.
pub fn refuses(command: &str, here: &Place, other: &Place) -> bool {
    match command {
        "copy" => is_inside(other),
        "move" | "new-link" => is_inside(here) || is_inside(other),
        // VS Code would save into the temporary folder, which is removed later.
        "rename" | "rename-many" | "new-folder" | "edit" | "permissions" | "trash" | "delete"
        | "open-vscode" => is_inside(here),
        _ => false,
    }
}

// ----- Opening -----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Tar,
    Zip,
    SevenZip,
    Rar,
}

fn find_kind(path: &Path) -> Option<Kind> {
    const ENDINGS: [(&str, Kind); 11] = [
        (".zip", Kind::Zip),
        (".7z", Kind::SevenZip),
        (".rar", Kind::Rar),
        (".tar", Kind::Tar),
        (".tar.gz", Kind::Tar),
        (".tgz", Kind::Tar),
        (".tar.bz2", Kind::Tar),
        (".tbz2", Kind::Tar),
        (".tar.xz", Kind::Tar),
        (".txz", Kind::Tar),
        (".tar.zst", Kind::Tar),
    ];
    let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
    ENDINGS.iter().find(|(ending, _)| name.ends_with(ending)).map(|(_, kind)| *kind)
}

pub fn is_archive(path: &Path) -> bool {
    find_kind(path).is_some()
}

/// Opens an archive. `state` is the folder of Ferro itself.
pub fn open(item: &Place, state: &Path) -> Next {
    if !item.is_local() {
        return Next::Note(COPY_HERE_FIRST.into());
    }
    let (path, name) = (item.path.clone(), format::name(&item.path));
    if leads_out(&path) {
        return Next::Note(LEADS_OUT.into());
    }
    let stamp: Stamp = match fs::metadata(&path) {
        Ok(meta) if meta.is_file() => (meta.len(), meta.modified().ok()),
        Ok(_) => return Next::Note(format!("{name} is not a file.")),
        Err(e) => return Next::Note(format!("{name} cannot be opened: {e}")),
    };
    let known = registry().opened.iter().find_map(|opened| {
        let same = opened.archive == path && opened.stamp == stamp && opened.root.is_dir();
        same.then(|| (opened.root.clone(), opened.complete))
    });
    if let Some((root, complete)) = known {
        return show(root, complete);
    }
    let home = disposal::home(state);
    Next::Work(Work::new(&format!("Opening {name}"), move |watch| {
        watch.say("Unpacking the archive…".into());
        unpack(&path, stamp, &home, watch, LEAST_FREE).unwrap_or_else(Next::Note)
    }))
}

fn show(root: PathBuf, complete: bool) -> Next {
    if complete {
        return Next::Open(Place::local(root));
    }
    let title = format!("{} could not be read completely", format::name(&root));
    let text = "It may be damaged. Some of its files can be missing or wrong.";
    Next::Ask(
        Form::new(&title, text)
            .button("Show what was read", Look::Main, move |_| Next::Open(Place::local(&root))),
    )
}

fn unpack(
    path: &Path,
    stamp: Stamp,
    home: &Path,
    watch: &Watch,
    least_free: u64,
) -> Result<Next, String> {
    let name = format::name(path);
    let broken = |e: std::io::Error| format!("{name} cannot be opened: {e}");
    let kind = find_kind(path).unwrap_or(Kind::Tar);
    let mut tool = system::choose_tool(kind, path)?;
    let mut draft = Draft::new(home).map_err(broken)?;
    let root = draft.folder.join("x").join(path.file_name().unwrap_or_default());
    fs::create_dir_all(&root).map_err(broken)?;
    system::place_source(&tool, path, &root).map_err(broken)?;
    let log = draft.folder.join("log");
    let output = File::create(&log).map_err(broken)?;
    // The names are safe in the folder of the program: the command line has only fixed words.
    tool.command.current_dir(&root).stdout(output.try_clone().map_err(broken)?).stderr(output);
    shell::prepare_group(&mut tool.command);
    let mut child = tool.command.spawn().map_err(broken)?;
    let group = shell::Group::new(&child);
    let is_stopped = || watch.is_stopped() || registry().closing.iter().any(|one| one == home);
    let ended = follow(&mut child, &root, least_free, &is_stopped);
    let status = match ended {
        Ok(Some(status)) => status,
        stopped => {
            group.stop(true);
            let _ = child.wait();
            return stopped.map(|_| Next::Nothing);
        }
    };
    // `unzip` and others say 1 after a warning. Everything was unpacked then.
    let complete = status.success() || (tool.warns_with_one && status.code() == Some(1));
    if !status.success() && wants_password(&log) {
        return Err(format!("{name} has a password. Ferro cannot open such archives."));
    }
    tidy(&root, &is_stopped);
    if is_stopped() {
        return Ok(Next::Nothing);
    }
    if !complete && fs::read_dir(&root).map_or(true, |mut items| items.next().is_none()) {
        return Err(format!("{name} cannot be opened. {}", system::HINT));
    }
    let (folder, lock) = (draft.folder.clone(), draft.lock.take());
    let (archive, shown) = (path.to_path_buf(), root.clone());
    registry().opened.push(Opened { folder, root, archive, stamp, complete, lock });
    Ok(show(shown, complete))
}

/// Waits for the end of the program. Gives nothing if it has to be stopped, or the reason.
fn follow(
    child: &mut Child,
    root: &Path,
    least_free: u64,
    is_stopped: &dyn Fn() -> bool,
) -> Result<Option<std::process::ExitStatus>, String> {
    // Most archives are small, and then the panel changes at once.
    let mut pause = Duration::from_millis(2);
    loop {
        if sys::read_free_space(root).is_some_and(|free| free < least_free) {
            return Err(format!(
                "The archive was not opened, because less than {} are free on the disk.",
                format::size(least_free)
            ));
        }
        if is_stopped() {
            return Ok(None);
        }
        match child.try_wait() {
            Ok(None) => std::thread::sleep(pause),
            ended => return ended.map_err(|e| format!("The archive cannot be opened: {e}")),
        }
        pause = (pause * 2).min(Duration::from_millis(50));
    }
}

/// Whether the program missed a password. Each has its own words.
fn wants_password(log: &Path) -> bool {
    let mut text = Vec::new();
    let read = File::open(log).and_then(|file| file.take(16 << 20).read_to_end(&mut text));
    let text = String::from_utf8_lossy(&text).to_ascii_lowercase();
    let words = ["incorrect pass", "wrong password", "password is incorrect", "is encrypted"];
    read.is_ok() && words.iter().any(|word| text.contains(word))
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests;
