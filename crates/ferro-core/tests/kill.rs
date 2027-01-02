//! Processes that die in the middle of a job.
//!
//! The test starts itself as a child. The child runs a job and kills itself with `SIGKILL` at a
//! chosen stop, or is killed from outside at a random moment. Then recovery runs, and every
//! original file must exist complete somewhere.
#![allow(missing_docs)]
mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::*;
use ferro_core::{Answer, Config, Engine, JobKind, Options, Probe, Request};

const JOBS: &[&str] = &[
    "copy",
    "move",
    "overwrite",
    "move-overwrite",
    "trash",
    "undo-copy",
    "undo-move",
    "undo-trash",
    "rename",
    #[cfg(windows)]
    "rename-case",
    "undo-rename",
    "chain",
    "undo-chain",
    "new-folder",
    "undo-new-folder",
];

fn config(root: &Path) -> Config {
    Config {
        state_dir: root.join("state"),
        home_trash: root.join("home/Trash"),
        probe: Probe::default(),
    }
}

/// Small files that are more than the fewest for a group.
const MANY: usize = 8;

/// Every file makes the test longer, and a group does the same on two disks.
fn has_many_files(job: &str, two_disks: bool) -> bool {
    !two_disks && ["copy", "overwrite"].contains(&job)
}

struct Case {
    dir: tempfile::TempDir,
    _other: Option<tempfile::TempDir>,
    root: PathBuf,
    to: PathBuf,
    job: &'static str,
    two_disks: bool,
    /// Every original file: its content.
    originals: Vec<Vec<u8>>,
}

impl Case {
    fn new(job: &'static str, two_disks: bool, seed: u64) -> Self {
        let dir = temp_dir();
        let root = real_path(dir.path());
        let other = if two_disks { other_disk() } else { None };
        let to = match &other {
            Some(other) => real_path(other.path()),
            None => root.join("to"),
        };
        fs::create_dir_all(&to).expect("to");
        let mut originals = Vec::new();
        let mut original = |path: PathBuf, size: usize| {
            let data = bytes(seed * 100 + originals.len() as u64, size);
            write(path, &data);
            originals.push(data);
        };
        let from = root.join("from/tree");
        original(from.join("small"), 100);
        original(from.join("sub/large"), 2_500_000);
        original(from.join("sub/deeper/one"), 5000);
        original(root.join("from/single"), 70_000);
        if job.contains("overwrite") {
            original(to.join("tree/small"), 200);
            original(to.join("single"), 300);
        } else if seed.is_multiple_of(2) {
            original(to.join("tree/other"), 50); // merge
        }
        // These are copied as one group, together with the other small files.
        if has_many_files(job, two_disks) {
            for i in 0..MANY {
                original(from.join(format!("many/{}/{i}", i % 2)), 400 + i);
            }
        }
        Self { dir, _other: other, root, to, job, two_disks, originals }
    }

    fn child(&self, stop: &str) -> Command {
        let mut command = Command::new(std::env::current_exe().expect("exe"));
        command
            .args(["--exact", "child_process", "--nocapture"])
            .env("FERRO_KILL_ROOT", &self.root)
            .env("FERRO_KILL_TO", &self.to)
            .env("FERRO_KILL_JOB", self.job)
            .env("FERRO_KILL_STOP", stop)
            .stdout(Stdio::null())
            .stderr(Stdio::inherit());
        command
    }

    /// Every original content must exist, and no wrong content may have a real name.
    fn check(&self, moment: &str) {
        let mut found: BTreeMap<Vec<u8>, usize> = BTreeMap::new();
        let engine = Engine::open(config(&self.root)).expect("engine");
        let trashed = engine.trash(std::slice::from_ref(&self.to));
        let disk_trash = trashed
            .into_iter()
            .filter(|e| e.original.starts_with(&self.to) && !e.stored.starts_with(&self.root))
            .map(|e| e.stored);
        let bases = [self.root.clone(), self.to.clone()].into_iter().chain(disk_trash);
        for base in bases {
            let mut paths = walk(&base);
            paths.push(base);
            for path in paths {
                let inside = path.strip_prefix(&self.root).unwrap_or(&path);
                let journal = inside.starts_with("state");
                let info = is_info(&path);
                if journal || info || !path.is_file() {
                    continue;
                }
                let data = fs::read(&path).expect("read");
                let temporary = path.to_string_lossy().contains(".part");
                assert!(
                    temporary || self.originals.contains(&data),
                    "{} {moment}: incomplete file {}",
                    self.job,
                    path.display()
                );
                *found.entry(data).or_default() += 1;
            }
        }
        for (index, original) in self.originals.iter().enumerate() {
            assert!(found.contains_key(original), "{} {moment}: lost file {index}", self.job);
        }
    }

    /// Recovers and continues, killing the recovery `kills` times first.
    fn recover_and_finish(&self, kills: usize) {
        for hit in 1..=kills {
            let _ = self.child(&format!("recover:{hit}")).status();
            self.check("after a killed recovery");
        }
        let engine = Engine::open(config(&self.root)).expect("engine");
        let left = engine.recover().expect("recover");
        self.check("after recovery");
        no_temporary_files(self.dir.path());
        no_temporary_files(&self.to);
        let again = engine.recover().expect("again");
        assert_eq!(left.len(), again.len());
        for job in left {
            let options = Options { on_conflict: Some(Answer::Overwrite), ..Options::default() };
            let undo = job.kind == JobKind::Undo;
            let job = engine.resume(job.id, options).expect("resume");
            let report = drive(&job, |q| panic!("{q:?}"));
            // Wine cannot change the case of a name.
            let may_fail = is_wine() && self.job == "rename-case";
            assert!(report.failed() == 0 || may_fail, "{} {report:#?}", self.job);
            self.check("after continuing");
            // A random kill can hit the first job, before the undo started.
            if undo == self.job.starts_with("undo") {
                self.check_result(&engine);
            }
        }
    }

    /// A continued job ends like a job that was never interrupted.
    fn check_result(&self, engine: &Engine) {
        let has = |path: &str| fs::read(self.to.join(path)).ok();
        if ["copy", "move", "overwrite", "move-overwrite"].contains(&self.job) {
            let names = ["tree/small", "tree/sub/large", "tree/sub/deeper/one", "single"];
            for (name, original) in names.iter().zip(&self.originals) {
                assert!(
                    has(name).as_ref() == Some(original),
                    "{}: {name} {:#?}",
                    self.job,
                    walk(&self.root)
                );
            }
            if has_many_files(self.job, self.two_disks) {
                let many = &self.originals[self.originals.len() - MANY..];
                for (i, original) in many.iter().enumerate() {
                    assert!(has(&format!("tree/many/{}/{i}", i % 2)).as_ref() == Some(original));
                }
            }
            let source_left = walk(&self.root.join("from")).len();
            assert_eq!(source_left == 0, self.job.starts_with("move"), "{}", self.job);
            let trashed = engine.trash(&[]).len();
            assert!(!self.job.contains("overwrite") || self._other.is_some() || trashed == 2);
        }
        let from = self.root.join("from");
        if self.job == "rename" {
            assert!(from.join("new name/small").exists() && !from.join("tree").exists());
        }
        if self.job == "chain" {
            assert!(from.join("single/small").exists() && from.join("other").is_file());
            assert!(!from.join("tree").exists());
        }
        if self.job == "rename-case" && !is_wine() {
            assert!(walk(&from).contains(&from.join("TREE")));
        }
        if self.job.ends_with("new-folder") {
            assert_eq!(from.join("new folder").exists(), !self.job.starts_with("undo"));
        }
        if self.job.starts_with("undo") {
            for (name, original) in
                ["tree/small", "tree/sub/large", "tree/sub/deeper/one", "single"]
                    .iter()
                    .zip(&self.originals)
            {
                let back = fs::read(self.root.join("from").join(name)).ok();
                assert!(back.as_ref() == Some(original), "{}: {name}", self.job);
            }
        }
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        if self._other.is_some() {
            empty_disk_trash(&config(&self.root), &self.to);
        }
    }
}

/// Not a test of its own: the child process of the other tests.
#[test]
fn child_process() {
    let Some(root) = std::env::var_os("FERRO_KILL_ROOT").map(PathBuf::from) else { return };
    let to = PathBuf::from(std::env::var_os("FERRO_KILL_TO").expect("to"));
    let job = std::env::var("FERRO_KILL_JOB").expect("job");
    let stop = std::env::var("FERRO_KILL_STOP").expect("stop");
    let mut config = config(&root);
    let armed = std::sync::Arc::new(AtomicUsize::new(0));
    let (recovering, number) = match stop.split_once(':') {
        Some((_, number)) => (true, number.parse().expect("number")),
        None => (false, stop.parse::<usize>().expect("number")),
    };
    let (hits, is_armed) = (AtomicUsize::new(0), std::sync::Arc::clone(&armed));
    config.probe = Probe::new(move |_, _| {
        if is_armed.load(Ordering::SeqCst) == 1 && hits.fetch_add(1, Ordering::SeqCst) + 1 == number
        {
            kill_self();
        }
        None
    });
    let engine = Engine::open(config).expect("engine");
    if recovering {
        armed.store(1, Ordering::SeqCst);
        engine.recover().expect("recover");
        return;
    }
    let sources = vec![root.join("from/tree"), root.join("from/single")];
    let (kind, undo) = match job.strip_prefix("undo-") {
        Some(kind) => (kind, true),
        None => (job.as_str(), false),
    };
    let request = match kind {
        "copy" | "overwrite" => Request::Copy { sources, target: to },
        "move" | "move-overwrite" => Request::Move { sources, target: to },
        "rename-case" => Request::Rename { source: sources[0].clone(), name: "TREE".into() },
        "rename" => Request::Rename { source: sources[0].clone(), name: "new name".into() },
        // The tree takes the name that the single file leaves.
        "chain" => Request::RenameMany {
            folder: root.join("from"),
            names: vec![("tree".into(), "single".into()), ("single".into(), "other".into())],
        },
        "new-folder" => Request::NewFolder { parent: root.join("from"), name: "new folder".into() },
        _ => Request::Trash(sources),
    };
    let plan = engine.plan(request).expect("plan");
    armed.store(usize::from(!undo), Ordering::SeqCst);
    let options = Options { on_conflict: Some(Answer::Overwrite), ..Options::default() };
    let first = engine.start(plan, options).expect("start");
    first.wait();
    if undo {
        armed.store(1, Ordering::SeqCst);
        engine.undo(first.id()).expect("undo").wait();
    }
}

/// Scenario: Killed at any point
/// Scenario: Killed in the middle on Windows
/// Scenario: Process is killed
/// Scenario: Leftover temporary file
/// Scenario: Continue the job
/// Scenario: Recovery is interrupted
/// Scenario: Killed while renaming several items
#[test]
fn killed_at_every_stop() {
    let cases = JOBS.iter().flat_map(|job| [(*job, false), (*job, true)]);
    let stops = AtomicUsize::new(0);
    in_parallel(cases.collect(), |(job, two_disks)| {
        for stop in 1.. {
            let case = Case::new(job, two_disks, stop);
            // A temporary file of another program must survive.
            let foreign = case.to.join(".ferro-0-0.part");
            write(&foreign, "foreign");
            let status = case.child(&stop.to_string()).status().expect("child");
            fs::remove_file(&foreign).expect("the foreign file is still there");
            case.check("after the kill");
            if !is_killed(status) {
                assert!(status.success(), "{job}: child failed");
                break; // the job ended before this stop
            }
            stops.fetch_add(1, Ordering::SeqCst);
            case.recover_and_finish(if stop % 3 == 0 { 1 + stop as usize / 3 % 6 } else { 0 });
        }
    });
    let stops = stops.into_inner();
    eprintln!("{stops} stops");
    assert!(stops > 100);
}

/// Scenario: Killed at any point
///
/// `FERRO_KILL_RUNS` sets the number of runs: 100 by default, 1,000 before a release.
#[test]
fn killed_at_random_moments() {
    let runs = std::env::var("FERRO_KILL_RUNS").ok().and_then(|n| n.parse().ok()).unwrap_or(100);
    let start = std::process::id() as u64;
    // The moments are spread over the life of a child on this machine.
    let started = std::time::Instant::now();
    for job in JOBS {
        assert!(Case::new(job, true, 1).child("0").status().expect("child").success());
    }
    let life = (started.elapsed().as_micros() as u64 / JOBS.len() as u64).max(1000);
    let next = AtomicUsize::new(0);
    in_parallel((0..runs).collect(), |_: usize| {
        // A child that ended before the kill does not count, so another one is started.
        for _ in 0..50 {
            let next = next.fetch_add(1, Ordering::SeqCst) as u64 + 1;
            let random = bytes(start * 1_000_003 + next, 8).try_into().expect("8 bytes");
            let random = u64::from_le_bytes(random);
            let job = JOBS[(random % JOBS.len() as u64) as usize];
            let case = Case::new(job, random & 1024 != 0, next);
            let mut child = case.child("0").spawn().expect("child");
            std::thread::sleep(Duration::from_micros((random >> 20) % life));
            let _ = child.kill();
            let status = child.wait().expect("wait");
            let killed = is_killed(status);
            assert!(killed || status.success(), "{job}: child failed");
            case.check(&format!("run {next}"));
            case.recover_and_finish((random >> 12 & 1) as usize);
            if killed {
                return;
            }
        }
        panic!("the children end too fast");
    });
}

/// Runs the cases on a few threads. Every case has its own folders and processes.
fn in_parallel<T: Send>(cases: Vec<T>, work: impl Fn(T) + Sync) {
    let queue = Mutex::new(cases);
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get().min(8));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let Some(case) = queue.lock().expect("queue").pop() else { break };
                    work(case);
                }
            });
        }
    });
}

/// The check above must be able to find a loss: a copy that is written directly under its final
/// name is detected when the process dies.
#[test]
fn a_broken_copy_is_detected() {
    let case = Case::new("copy", false, 1);
    let half = &case.originals[1][..1_000_000];
    write(case.to.join("tree/sub/large"), half);
    assert!(std::panic::catch_unwind(|| case.check("broken")).is_err());
    fs::remove_file(case.to.join("tree/sub/large")).expect("remove");
    case.check("whole");
    fs::remove_file(case.root.join("from/single")).expect("lose");
    assert!(std::panic::catch_unwind(|| case.check("lost")).is_err());
}
