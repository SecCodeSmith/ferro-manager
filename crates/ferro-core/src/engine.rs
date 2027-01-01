//! The entry point of the library.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{Error, Reason};
use crate::fsx::Probe;
use crate::job::{Answer, Job, Options, Outcome, Progress, Report, Shared};
use crate::journal::{JobLock, JobState, JobSummary, Journal, NewJob};
use crate::plan::{self, Item, JobKind, Plan, Request, Status};
use crate::recover::Known;
use crate::trash::{self, TrashEntry};
use crate::worker::{Worker, WorkerLinks};
use crate::{recover, sys, undo};

/// Where Ferro keeps its own data.
#[derive(Debug, Clone)]
pub struct Config {
    /// The folder of the journal, normally `~/.local/state/ferro` or `%LOCALAPPDATA%\Ferro`.
    pub state_dir: PathBuf,
    /// The home trash, normally `~/.local/share/Trash`. On Windows it is empty, and every drive
    /// uses its Recycle Bin. A folder that is set there is used like one, for its own drive.
    pub home_trash: PathBuf,
    /// Stops for tests.
    #[doc(hidden)]
    pub probe: Probe,
}

impl Config {
    /// Uses the folders of the current user: the XDG ones, or `%LOCALAPPDATA%` on Windows.
    pub fn from_env() -> Result<Self, Error> {
        let missing = || Error::Journal("the home folder is not known".into());
        Ok(Self {
            state_dir: sys::find_state_folder().ok_or_else(missing)?,
            home_trash: sys::find_home_trash().ok_or_else(missing)?,
            probe: Probe::default(),
        })
    }
}

/// A job that was stopped by a crash or an error.
#[derive(Debug, Clone)]
pub struct Interrupted {
    /// The job's number, for [`Engine::resume`] and [`Engine::dismiss`].
    pub id: i64,
    /// What it did.
    pub kind: JobKind,
    /// Items that are finished.
    pub finished: usize,
    /// Items that are left.
    pub remaining: usize,
    /// The first item that is left.
    pub next: Option<PathBuf>,
}

/// Plans and runs file jobs.
#[derive(Debug, Clone)]
pub struct Engine {
    config: Arc<Config>,
}

impl Engine {
    /// The folder where Ferro keeps what must survive a crash.
    pub fn state_dir(&self) -> &Path {
        &self.config.state_dir
    }
}

/// Numbers grow with time and are never used twice by this process.
fn new_id() -> i64 {
    static LAST: Mutex<i64> = Mutex::new(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    *last = i64::try_from(now).unwrap_or(i64::MAX - 1).max(*last + 1);
    *last
}

/// The work of one job.
pub(crate) struct Task {
    pub id: i64,
    pub plan: Plan,
    pub options: Options,
    /// What was done before an interruption.
    pub known: Known,
    /// The journal does not know the job yet.
    is_new: bool,
}

/// A task with the locks that keep other processes away from its jobs.
struct Launch {
    lock: JobLock,
    undone_lock: Option<JobLock>,
    task: Task,
}

impl Task {
    /// Returns the report, and whether the job is over. A stopped one can still be recovered.
    fn run(self, config: &Config, mut links: WorkerLinks) -> (Report, bool) {
        if self.is_new
            && let Err(e) = self.store_new_job(&mut links.journal)
        {
            return (stopped_report(e), true);
        }
        let report = Worker::new(self, config, links).run();
        let is_over = !matches!(report.outcome, Outcome::Stopped(_));
        (report, is_over)
    }

    /// Checks a confirmed delete once more, and stores the job before its first step.
    fn store_new_job(&self, journal: &mut Journal) -> Result<(), Error> {
        let Plan { kind, undoes, ref items, .. } = self.plan;
        if kind == JobKind::Delete {
            let (found, confirmed) = (plan::count_items_again(items), items.len());
            if found != confirmed {
                return Err(Error::ConfirmationOutdated { confirmed, found });
            }
        }
        journal.store_job(&NewJob {
            id: self.id,
            kind,
            verify: self.options.verify.unwrap_or(kind != JobKind::Copy),
            target: self.plan.target.as_deref(),
            undoes,
            items,
        })
    }
}

fn stopped_report(error: Error) -> Report {
    Report { outcome: Outcome::Stopped(error), items: Vec::new() }
}

/// Items that were finished before an interruption count as done.
fn progress_before(plan: &Plan) -> Progress {
    let finished = || plan.items.iter().filter(|item| item.status != Status::Pending);
    Progress {
        items_total: plan.items.len(),
        items_done: finished().count(),
        bytes_total: plan.total_bytes,
        bytes_done: finished().map(Item::bytes).sum(),
        ..Progress::default()
    }
}

impl Engine {
    /// Opens the journal, creates it if needed, and removes finished jobs older than 30 days.
    pub fn open(config: Config) -> Result<Self, Error> {
        let engine = Self { config: Arc::new(config) };
        engine.open_journal()?.remove_old(SystemTime::now())?;
        Ok(engine)
    }

    fn open_journal(&self) -> Result<Journal, Error> {
        Journal::open(&self.config.state_dir, &self.config.probe)
    }

    /// Finds out what a job would do. No file is changed.
    pub fn plan(&self, request: Request) -> Result<Plan, Error> {
        plan::plan(request)
    }

    /// Starts a job on its own thread and returns at once.
    pub fn start(&self, plan: Plan, options: Options) -> Result<Job, Error> {
        if plan.kind == JobKind::Delete && options.confirmed_items != Some(plan.items.len()) {
            return Err(Error::ConfirmationNeeded { expected: plan.items.len() });
        }
        let id = new_id();
        let lock = JobLock::try_acquire(&self.config.state_dir, id)?.ok_or(Error::JobInUse)?;
        let task = Task { id, plan, options, known: Known::default(), is_new: true };
        self.spawn(Launch { lock, undone_lock: None, task })
    }

    /// Runs a job on its own thread.
    fn spawn(&self, launch: Launch) -> Result<Job, Error> {
        let journal = self.open_journal()?;
        let shared = Arc::new(Shared::default());
        shared.update(|progress| *progress = progress_before(&launch.task.plan));
        let (events, receiver) = mpsc::channel();
        let job = Job { id: launch.task.id, shared: Arc::clone(&shared), events: receiver };
        let config = Arc::clone(&self.config);
        let work = move || {
            let Launch { lock, undone_lock, task } = launch;
            let (ended, events_end) = (Arc::clone(&shared), events.clone());
            let run = catch_unwind(AssertUnwindSafe(move || {
                task.run(&config, WorkerLinks { journal, shared, events })
            }));
            let (report, is_over) = run.unwrap_or_else(|_| {
                (stopped_report(Error::Journal("an internal error stopped the job".into())), false)
            });
            if is_over {
                lock.release_and_remove();
            } else {
                drop(lock);
            }
            drop(undone_lock);
            ended.publish_end(&events_end, report);
        };
        std::thread::Builder::new()
            .name("ferro-job".into())
            .spawn(work)
            .map_err(|e| Error::Journal(e.to_string()))?;
        Ok(job)
    }

    /// The newest jobs, newest first.
    pub fn history(&self, limit: usize) -> Result<Vec<JobSummary>, Error> {
        self.open_journal()?.read_history(limit)
    }

    /// Reverses the finished steps of a job. Items that changed since then are skipped and
    /// reported, and nothing is overwritten.
    pub fn undo(&self, id: i64) -> Result<Job, Error> {
        let old_lock = JobLock::try_acquire(&self.config.state_dir, id)?.ok_or(Error::JobInUse)?;
        let journal = self.open_journal()?;
        if !journal.read_history(usize::MAX >> 1)?.iter().any(|job| job.id == id && job.can_undo) {
            old_lock.release_and_remove();
            return Err(Error::NoSuchJob);
        }
        let plan = undo::plan_undo(id, &journal.read_items(id)?, &journal.read_steps(id)?);
        let new = new_id();
        let lock = JobLock::try_acquire(&self.config.state_dir, new)?.ok_or(Error::JobInUse)?;
        let options = Options { on_conflict: Some(Answer::Skip), ..Options::default() };
        let task = Task { id: new, plan, options, known: Known::default(), is_new: true };
        self.spawn(Launch { lock, undone_lock: Some(old_lock), task })
    }

    /// Finds jobs whose process died, repairs what they left behind, and returns every job that
    /// can be continued. Jobs that run in another process are left alone.
    pub fn recover(&self) -> Result<Vec<Interrupted>, Error> {
        let mut journal = self.open_journal()?;
        for id in journal.list_jobs_in_state(JobState::Running)? {
            let Some(lock) = JobLock::try_acquire(&self.config.state_dir, id)? else { continue };
            // It may have ended between the two calls.
            if journal.read_job_state(id)? != Some(JobState::Running) {
                lock.release_and_remove();
            } else if recover::find_path_on_missing_disk(&journal, id)?.is_none() {
                recover::recover(&mut journal, &self.config.probe, id)?;
            }
        }
        let mut found = Vec::new();
        for id in journal.list_jobs_in_state(JobState::Interrupted)? {
            let (kind, ..) = journal.read_job_header(id)?;
            let items = journal.read_items(id)?;
            let mut left = items.iter().filter(|item| item.status == Status::Pending);
            let next = left.next().map(|item| item.source.clone());
            let remaining = left.count() + usize::from(next.is_some());
            found.push(Interrupted {
                id,
                kind,
                finished: items.len() - remaining,
                remaining,
                next,
            });
        }
        Ok(found)
    }

    fn take_interrupted(&self, id: i64) -> Result<(JobLock, Journal), Error> {
        let lock = JobLock::try_acquire(&self.config.state_dir, id)?.ok_or(Error::JobInUse)?;
        let mut journal = self.open_journal()?;
        match journal.read_job_state(id)? {
            Some(JobState::Interrupted | JobState::Running) => {
                if let Some(path) = recover::find_path_on_missing_disk(&journal, id)? {
                    return Err(Error::Path { path, reason: Reason::NotFound });
                }
                // A job that stopped with an error was not checked yet, and checking again is safe.
                recover::recover(&mut journal, &self.config.probe, id)?;
                Ok((lock, journal))
            }
            _ => {
                lock.release_and_remove();
                Err(Error::NoSuchJob)
            }
        }
    }

    /// Continues an interrupted job. Finished items are not processed again.
    pub fn resume(&self, id: i64, options: Options) -> Result<Job, Error> {
        let (lock, journal) = self.take_interrupted(id)?;
        let (kind, verify, target) = journal.read_job_header(id)?;
        let items = journal.read_items(id)?;
        let known = recover::find_finished_work(&items, &journal.read_steps(id)?);
        journal.set_job_state(id, JobState::Running)?;
        let plan = Plan {
            kind,
            target,
            total_bytes: items.iter().map(Item::bytes).sum(),
            items,
            undoes: None,
            conflicts: Vec::new(),
            problems: Vec::new(),
            free_bytes: None,
        };
        let on_conflict = match kind {
            JobKind::Undo => Some(Answer::Skip),
            _ => options.on_conflict,
        };
        let options = Options { verify: options.verify.or(Some(verify)), on_conflict, ..options };
        let task = Task { id, plan, options, known, is_new: false };
        self.spawn(Launch { lock, undone_lock: None, task })
    }

    /// Gives an interrupted job up. Everything that is finished stays and can be undone.
    pub fn dismiss(&self, id: i64) -> Result<(), Error> {
        let (lock, mut journal) = self.take_interrupted(id)?;
        recover::mark_rest_as_skipped(&mut journal, id)?;
        lock.release_and_remove();
        Ok(())
    }

    /// The items in the home trash, and in the trash of the disks that hold one of `places`.
    pub fn trash(&self, places: &[PathBuf]) -> Vec<TrashEntry> {
        trash::list_entries(&self.config.probe, &self.config.home_trash, places)
    }
}
