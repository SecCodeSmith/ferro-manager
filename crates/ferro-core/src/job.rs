//! The caller's side of a running job.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use std::sync::Arc;

use crate::copy::Note;
use crate::error::{Error, Reason};
use crate::plan::{FileInfo, Status};

/// Choices that are made before a job starts.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Compare every copy with its source. Without a value, moves between file systems are
    /// checked, because the source is removed afterwards, and copies are not.
    pub verify: Option<bool>,
    /// One answer for all names that are in use. Without it the job asks.
    pub on_conflict: Option<Answer>,
    /// The confirmed number of items, needed for permanent delete only.
    pub confirmed_items: Option<usize>,
}

/// A decision that only the caller can make. The job waits for the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Question {
    /// The target name is in use.
    Conflict {
        /// The item to copy or move.
        source: PathBuf,
        /// The path that is in use.
        target: PathBuf,
        /// Details of the item to copy or move.
        source_info: FileInfo,
        /// Details of the item that is there.
        target_info: FileInfo,
    },
    /// The source changed while it was copied.
    SourceChanged(PathBuf),
    /// The item to overwrite cannot be moved to trash.
    TrashUnavailable(PathBuf),
    /// The file system has no way to rename without the risk of replacing a file that another
    /// program creates at the same moment.
    NoSafeRename(PathBuf),
    /// The target is full. The job is paused until space is freed.
    DiskFull(PathBuf),
}

/// An answer to a [`Question`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Leave this item out.
    Skip,
    /// Use a free name for the new item.
    KeepBoth,
    /// Move the old item to trash and use its name.
    Overwrite,
    /// Replace the old file without trash.
    ReplacePermanently,
    /// Continue although the file system has no safe rename.
    Proceed,
    /// Try the item again.
    Retry,
}

impl Question {
    /// The answers that fit this question.
    pub fn answers(&self) -> &'static [Answer] {
        match self {
            Self::Conflict { .. } => &[Answer::Skip, Answer::KeepBoth, Answer::Overwrite],
            Self::SourceChanged(_) | Self::DiskFull(_) => &[Answer::Skip, Answer::Retry],
            Self::TrashUnavailable(_) => &[Answer::Skip, Answer::ReplacePermanently],
            Self::NoSafeRename(_) => &[Answer::Skip, Answer::Proceed],
        }
    }
}

/// Something the caller must see. Events are never dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The job waits for [`Job::answer`].
    Question(Question),
    /// The job ended and [`Job::report`] is ready.
    Ended,
}

/// What a job is doing right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    /// It works.
    #[default]
    Running,
    /// The caller paused it.
    Paused,
    /// It waits for an answer.
    Waiting,
    /// It ended.
    Ended,
}

/// The newest state of a job.
#[derive(Debug, Clone, Default)]
pub struct Progress {
    /// What the job is doing.
    pub phase: Phase,
    /// Items that are finished, skipped or failed.
    pub items_done: usize,
    /// All planned items.
    pub items_total: usize,
    /// Copied bytes.
    pub bytes_done: u64,
    /// All bytes to copy.
    pub bytes_total: u64,
    /// The item in work.
    pub current: PathBuf,
}

/// How a job ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Every item was processed.
    Finished,
    /// The caller cancelled it.
    Cancelled,
    /// It could not go on.
    Stopped(Error),
}

/// How one item ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemReport {
    /// The item.
    pub source: PathBuf,
    /// Where it is now, for items that were copied, moved or restored.
    pub target: Option<PathBuf>,
    /// The result.
    pub status: Status,
    /// Why it was not done.
    pub reason: Option<Reason>,
    /// Details that were lost.
    pub notes: Vec<Note>,
}

/// The result of a job, with every planned item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// How the job ended.
    pub outcome: Outcome,
    /// One entry for each planned item.
    pub items: Vec<ItemReport>,
}

impl Report {
    fn count(&self, status: Status) -> usize {
        self.items.iter().filter(|item| item.status == status).count()
    }

    /// Items that were done.
    pub fn done(&self) -> usize {
        self.count(Status::Done)
    }

    /// Items that were skipped.
    pub fn skipped(&self) -> usize {
        self.count(Status::Skipped)
    }

    /// Items that failed.
    pub fn failed(&self) -> usize {
        self.count(Status::Failed)
    }
}

#[derive(Default)]
struct Control {
    paused: bool,
    cancelled: bool,
    /// The job handle is gone, so nobody can answer.
    alone: bool,
    asked: Option<Question>,
    answer: Option<(Answer, bool)>,
    report: Option<Report>,
}

/// State shared by the caller and the worker. Progress keeps only its newest value, so a caller
/// that stops reading costs no memory.
#[derive(Default)]
pub(crate) struct Shared {
    control: Mutex<Control>,
    changed: Condvar,
    progress: Mutex<Progress>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The worker must stop.
pub(crate) struct Cancelled;

impl Shared {
    pub fn update(&self, change: impl FnOnce(&mut Progress)) {
        change(&mut lock(&self.progress));
    }

    /// Waits while the job is paused.
    pub fn wait_while_paused(&self) -> Result<(), Cancelled> {
        let mut control = lock(&self.control);
        if control.paused && !control.cancelled {
            self.update(|p| p.phase = Phase::Paused);
            while control.paused && !control.cancelled {
                control = self.changed.wait(control).unwrap_or_else(PoisonError::into_inner);
            }
            self.update(|p| p.phase = Phase::Running);
        }
        if control.cancelled { Err(Cancelled) } else { Ok(()) }
    }

    pub fn ask(
        &self,
        events: &Sender<Event>,
        question: Question,
    ) -> Result<(Answer, bool), Cancelled> {
        let mut control = lock(&self.control);
        control.answer = None;
        control.asked = Some(question.clone());
        self.update(|p| p.phase = Phase::Waiting);
        let full = matches!(question, Question::DiskFull(_));
        let _ = events.send(Event::Question(question));
        let answer = loop {
            if control.cancelled || (control.alone && full) {
                break Err(Cancelled);
            }
            if let Some(answer) = control.answer.take() {
                break Ok(answer);
            }
            if control.alone {
                break Ok((Answer::Skip, true));
            }
            control = self.changed.wait(control).unwrap_or_else(PoisonError::into_inner);
        };
        control.asked = None;
        self.update(|p| p.phase = Phase::Running);
        answer
    }

    pub fn publish_end(&self, events: &Sender<Event>, report: Report) {
        self.update(|p| p.phase = Phase::Ended);
        // Under one lock, so that nobody sees the report without the event or the other way round.
        let mut control = lock(&self.control);
        control.report = Some(report);
        let _ = events.send(Event::Ended);
        self.changed.notify_all();
    }
}

/// A running or ended job. If it is dropped, the job goes on and skips everything it would ask.
pub struct Job {
    pub(crate) id: i64,
    pub(crate) shared: Arc<Shared>,
    pub(crate) events: Receiver<Event>,
}

impl Job {
    /// The job's number in the history.
    pub fn id(&self) -> i64 {
        self.id
    }

    /// The newest progress.
    pub fn progress(&self) -> Progress {
        lock(&self.shared.progress).clone()
    }

    /// The next event, if there is one.
    pub fn try_event(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    /// Waits for the next event.
    pub fn next_event(&self, timeout: Duration) -> Option<Event> {
        self.events.recv_timeout(timeout).ok()
    }

    fn control(&self, change: impl FnOnce(&mut Control)) {
        change(&mut lock(&self.shared.control));
        self.shared.changed.notify_all();
    }

    /// Pauses the job, also in the middle of a file.
    pub fn pause(&self) {
        self.control(|c| c.paused = true);
    }

    /// Continues a paused job. A job that waits for free space tries again.
    pub fn resume(&self) {
        self.control(|c| {
            c.paused = false;
            if matches!(c.asked, Some(Question::DiskFull(_))) {
                c.answer = Some((Answer::Retry, false));
            }
        });
    }

    /// Cancels the job. Finished files stay; the unfinished file is removed.
    pub fn cancel(&self) {
        self.control(|c| c.cancelled = true);
    }

    /// Answers the open question. `for_all` uses the answer for all later questions of the same
    /// kind. Returns `false` if there is no open question or the answer does not fit it.
    pub fn answer(&self, answer: Answer, for_all: bool) -> bool {
        let mut fits = false;
        self.control(|c| {
            fits = c.asked.as_ref().is_some_and(|q| q.answers().contains(&answer));
            if fits {
                c.answer = Some((answer, for_all));
            }
        });
        fits
    }

    /// The report, once the job ended.
    pub fn report(&self) -> Option<Report> {
        lock(&self.shared.control).report.clone()
    }

    /// Waits for the end. Questions must be answered from another place or be decided in
    /// [`Options`], otherwise this does not return.
    pub fn wait(&self) -> Report {
        let mut control = lock(&self.shared.control);
        loop {
            if let Some(report) = &control.report {
                return report.clone();
            }
            control = self.shared.changed.wait(control).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.control(|c| {
            c.alone = true;
            c.paused = false;
        });
    }
}
