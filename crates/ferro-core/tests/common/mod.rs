//! Helpers for all scenario tests.
#![allow(dead_code, missing_docs)]

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ferro_core::{
    Answer, Config, Engine, Event, Job, Options, Plan, Probe, Question, Report, Request,
};
use tempfile::TempDir;

pub const EXDEV: i32 = 18;
pub const EINVAL: i32 = 22;
pub const ENOSPC: i32 = 28;
pub const EPERM: i32 = 1;
pub const ENOTSUP: i32 = 95;

/// One disk with a source folder, a target folder, a trash and a journal.
pub struct World {
    pub dir: TempDir,
    pub other: Option<TempDir>,
    pub root: PathBuf,
    pub from: PathBuf,
    pub to: PathBuf,
    pub config: Config,
}

/// `FERRO_TEST_DIR` selects the file system that is tested.
pub fn temp_dir() -> TempDir {
    match std::env::var_os("FERRO_TEST_DIR") {
        Some(base) => tempfile::tempdir_in(base).expect("temp dir"),
        None => tempfile::tempdir().expect("temp dir"),
    }
}

impl World {
    pub fn new() -> Self {
        Self::in_dir(temp_dir())
    }

    pub fn in_dir(dir: TempDir) -> Self {
        let root = dir.path().canonicalize().expect("root");
        let (from, to) = (root.join("from"), root.join("to"));
        fs::create_dir(&from).expect("from");
        fs::create_dir(&to).expect("to");
        let config = Config {
            state_dir: root.join("state/ferro"),
            home_trash: root.join("home/Trash"),
            probe: Probe::default(),
        };
        Self { dir, other: None, root, from, to, config }
    }

    /// The target is on another file system. `None` if this machine has only one.
    pub fn two_disks() -> Option<Self> {
        let mut world = Self::new();
        let base = std::env::var_os("FERRO_TEST_OTHER_DIR").unwrap_or("/dev/shm".into());
        let other = tempfile::tempdir_in(base).ok()?;
        let to = other.path().canonicalize().ok()?;
        if fs::metadata(&to).ok()?.dev() == fs::metadata(&world.root).ok()?.dev() {
            eprintln!("skipped: only one file system");
            return None;
        }
        world.to = to;
        world.other = Some(other);
        Some(world)
    }

    pub fn probe(&mut self, f: impl Fn(&str, &Path) -> Option<i32> + Send + Sync + 'static) {
        self.config.probe = Probe::new(f);
    }

    pub fn engine(&self) -> Engine {
        Engine::open(self.config.clone()).expect("engine")
    }

    pub fn copy(&self, names: &[&str]) -> Request {
        Request::Copy { sources: self.sources(names), target: self.to.clone() }
    }

    pub fn moving(&self, names: &[&str]) -> Request {
        Request::Move { sources: self.sources(names), target: self.to.clone() }
    }

    fn sources(&self, names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(|name| self.from.join(name)).collect()
    }

    pub fn plan(&self, request: Request) -> Plan {
        self.engine().plan(request).expect("plan")
    }

    /// Runs a job that must not ask anything.
    pub fn run(&self, request: Request) -> Report {
        self.run_with(request, Options::default(), |q| panic!("unexpected question {q:?}"))
    }

    pub fn run_with(
        &self,
        request: Request,
        options: Options,
        answer: impl FnMut(&Question) -> Answer,
    ) -> Report {
        let engine = self.engine();
        let plan = engine.plan(request).expect("plan");
        drive(&engine.start(plan, options).expect("start"), answer)
    }

    pub fn trashed(&self) -> Vec<ferro_core::TrashEntry> {
        let mut entries = self.engine().trash(&[self.from.clone(), self.to.clone()]);
        entries.retain(|e| e.original.starts_with(&self.root) || e.original.starts_with(&self.to));
        entries
    }

    pub fn undo_last(&self) -> Report {
        let engine = self.engine();
        let last = engine.history(1).expect("history").remove(0);
        engine.undo(last.id).expect("undo").wait()
    }
}

/// Tests on another disk leave items in the trash of that disk.
pub fn empty_disk_trash(config: &Config, to: &Path) {
    let Ok(engine) = Engine::open(Config { probe: Probe::default(), ..config.clone() }) else {
        return;
    };
    for entry in engine.trash(&[to.to_path_buf()]) {
        if entry.original.starts_with(to) && !entry.stored.starts_with(&config.home_trash) {
            let _ = fs::remove_dir_all(&entry.stored).or_else(|_| fs::remove_file(&entry.stored));
            let mut info = entry.stored.file_name().expect("name").to_os_string();
            info.push(".trashinfo");
            let _ = fs::remove_file(entry.stored.with_file_name("../info").join(info));
        }
    }
}

impl Drop for World {
    fn drop(&mut self) {
        if self.other.is_some() {
            empty_disk_trash(&self.config, &self.to);
        }
    }
}

/// Answers every question of a job until it ends.
pub fn drive(job: &Job, mut answer: impl FnMut(&Question) -> Answer) -> Report {
    loop {
        match job.next_event(Duration::from_secs(60)).expect("job hangs") {
            Event::Question(question) => {
                assert!(job.answer(answer(&question), false), "answer does not fit");
            }
            Event::Ended => return job.report().expect("report"),
        }
    }
}

pub fn write(path: impl AsRef<Path>, text: impl AsRef<[u8]>) {
    let path = path.as_ref();
    fs::create_dir_all(path.parent().expect("parent")).expect("folders");
    fs::write(path, text).expect("write");
}

pub fn read(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path.as_ref()).unwrap_or_else(|e| panic!("{}: {e}", path.as_ref().display()))
}

pub fn gone(path: impl AsRef<Path>) -> bool {
    fs::symlink_metadata(path).is_err()
}

pub fn no_temporary_files(dir: &Path) {
    for path in walk(dir) {
        assert!(!path.to_string_lossy().contains(".part"), "left over: {}", path.display());
    }
}

/// All items below a folder.
pub fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut open = vec![dir.to_path_buf()];
    while let Some(dir) = open.pop() {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                open.push(path.clone());
            }
            found.push(path);
        }
    }
    found
}

/// Every item below a folder with its content, for comparing before and after.
pub fn snapshot(dir: &Path) -> BTreeMap<PathBuf, (u32, Vec<u8>)> {
    walk(dir)
        .into_iter()
        .map(|path| {
            let meta = fs::symlink_metadata(&path).expect("metadata");
            let content = if meta.is_file() {
                fs::read(&path).unwrap_or_default()
            } else if meta.is_symlink() {
                fs::read_link(&path).expect("link").as_os_str().as_bytes().to_vec()
            } else {
                Vec::new()
            };
            (path.strip_prefix(dir).expect("inside").to_path_buf(), (meta.mode(), content))
        })
        .collect()
}

/// Repeatable content that is not all zero.
pub fn bytes(seed: u64, length: usize) -> Vec<u8> {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut data = Vec::with_capacity(length + 8);
    while data.len() < length {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        data.extend_from_slice(&state.to_le_bytes());
    }
    data.truncate(length);
    data
}

/// A tree with nested folders, an empty file, links, unusual modes and a name that is not UTF-8.
pub fn build_tree(root: &Path, seed: u64) {
    write(root.join("one.txt"), "one");
    write(root.join("empty"), "");
    write(root.join("deep/er/two.bin"), bytes(seed, 300_000));
    write(root.join("deep/three.sh"), "#!/bin/sh\n");
    fs::create_dir(root.join("nothing inside")).expect("folder");
    let _ = fs::write(root.join(OsStr::from_bytes(b"bad\xff name")), "bytes");
    let _ = symlink("one.txt", root.join("link"));
    let _ = symlink("/no/such/file", root.join("broken"));
    let _ = fs::set_permissions(root.join("deep/three.sh"), PermissionsExt::from_mode(0o750));
    let _ = fs::set_permissions(root.join("deep"), PermissionsExt::from_mode(0o711));
}

pub fn is_root() -> bool {
    let root = rustix::process::geteuid().is_root();
    if root {
        eprintln!("skipped: root ignores permissions");
    }
    root
}

/// Runs `f` only once.
pub fn once(f: impl Fn() + Send + Sync) -> impl Fn() + Send + Sync {
    let ran = AtomicBool::new(false);
    move || {
        if !ran.swap(true, Ordering::SeqCst) {
            f();
        }
    }
}
