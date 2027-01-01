//! Running jobs without their looks.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ferro_core::{Answer, Event, Job, JobKind, Phase, Progress, Report, Request, Status};
use ferro_remote::{Connection, Place, Removal, Transfer};

use crate::format;

/// What the interface knows about a job besides its progress.
#[derive(Debug, Clone)]
pub struct About {
    pub kind: JobKind,
    pub what: String,
    /// The chosen items, for asking again.
    pub sources: Vec<PathBuf>,
    pub target: Option<PathBuf>,
}

impl About {
    /// An undo, or a continued job. What it works on is known only to the journal.
    pub fn earlier_job(kind: JobKind, what: String) -> Self {
        Self { kind, what, sources: Vec::new(), target: None }
    }

    /// Where the one item of a rename or a new folder is now.
    pub fn new_path(&self) -> Option<&Path> {
        match self.kind {
            JobKind::Rename => self.target.as_deref(),
            JobKind::NewFolder => self.sources.first().map(PathBuf::as_path),
            _ => None,
        }
    }

    /// The folder and the new names after several items were renamed.
    pub fn new_names(&self, report: &Report) -> Option<(Place, HashSet<OsString>)> {
        if self.kind != JobKind::Rename || self.target.is_some() {
            return None;
        }
        // The job knows the real folder, and the panel can show it through a link.
        let folder = self.sources.first()?.parent()?;
        let done = report.items.iter().filter(|item| item.status == Status::Done);
        let names = done.filter_map(|item| Some(item.target.as_ref()?.file_name()?.to_os_string()));
        Some((Place::local(folder), names.collect()))
    }
}

/// The folder or the path that a job leads to, for telling the person.
pub fn find_target(request: &Request) -> Option<PathBuf> {
    match request {
        Request::Copy { target, .. } | Request::Move { target, .. } => Some(target.clone()),
        Request::Rename { source, name } => Some(source.with_file_name(name)),
        _ => None,
    }
}

/// A job that runs in the background. The apps know only this, not what kind of job it is.
pub trait RunningJob {
    fn progress(&self) -> Progress;
    fn pause(&self);
    fn resume(&self);
    fn cancel(&self);
    fn answer(&self, answer: Answer, for_all: bool);
    fn try_event(&self) -> Option<Event>;
    /// The result, after it ended.
    fn report(&self) -> Option<Report>;

    /// The number for undo. Not every job can be undone.
    fn undo_id(&self) -> Option<i64> {
        None
    }

    /// Where the job works, for questions about its items.
    fn ends(&self) -> Ends<'_> {
        Ends::default()
    }

    /// Pauses a running job and continues a paused one.
    fn toggle_pause(&self) {
        match self.progress().phase {
            Phase::Paused => self.resume(),
            _ => self.pause(),
        }
    }
}

/// The two ends of a job.
#[derive(Clone, Copy, Default)]
pub struct Ends<'a> {
    pub from: Option<&'a Place>,
    pub to: Option<&'a Place>,
}

impl Ends<'_> {
    /// A job that does not name its places works on this computer and has a trash.
    pub fn have_trash(self) -> bool {
        self.from.is_none() && self.to.is_none()
    }

    pub fn use_connection(self, connection: &Arc<Connection>) -> bool {
        [self.from, self.to].into_iter().flatten().any(|place| place.uses(connection))
    }
}

impl RunningJob for Job {
    fn progress(&self) -> Progress {
        self.progress()
    }
    fn pause(&self) {
        self.pause();
    }
    fn resume(&self) {
        self.resume();
    }
    fn cancel(&self) {
        self.cancel();
    }
    fn answer(&self, answer: Answer, for_all: bool) {
        self.answer(answer, for_all);
    }
    fn try_event(&self) -> Option<Event> {
        self.try_event()
    }
    fn report(&self) -> Option<Report> {
        self.report()
    }
    fn undo_id(&self) -> Option<i64> {
        Some(self.id())
    }
}

/// A copy, move or delete with a server.
pub struct ServerJob {
    transfer: Transfer,
    from: Place,
    /// Nothing for a delete.
    to: Option<Place>,
}

impl ServerJob {
    pub fn copy_or_move(
        moving: bool,
        from: Place,
        sources: Vec<PathBuf>,
        to: Place,
        on_conflict: Option<Answer>,
    ) -> Result<Self, ferro_core::Error> {
        let start = if moving { Transfer::start_move } else { Transfer::start };
        let transfer = start(&from, sources, &to, on_conflict)?;
        Ok(Self { transfer, from, to: Some(to) })
    }

    pub fn delete(from: Place, removal: Removal) -> Self {
        Self { transfer: removal.start(), from, to: None }
    }
}

impl RunningJob for ServerJob {
    fn progress(&self) -> Progress {
        self.transfer.progress()
    }
    fn pause(&self) {
        self.transfer.pause();
    }
    fn resume(&self) {
        self.transfer.resume();
    }
    fn cancel(&self) {
        self.transfer.cancel();
    }
    fn answer(&self, answer: Answer, for_all: bool) {
        self.transfer.answer(answer, for_all);
    }
    fn try_event(&self) -> Option<Event> {
        self.transfer.try_event()
    }
    fn report(&self) -> Option<Report> {
        self.transfer.report()
    }
    fn ends(&self) -> Ends<'_> {
        Ends { from: Some(&self.from), to: self.to.as_ref() }
    }
}

/// Measures the speed and describes the progress.
#[derive(Debug, Clone, Copy)]
pub struct Meter {
    /// Time and copied bytes of the last measurement.
    measured: (Instant, u64),
    speed: f64,
}

impl Default for Meter {
    fn default() -> Self {
        Self { measured: (Instant::now(), 0), speed: 0.0 }
    }
}

impl Meter {
    /// The part that is done, from 0 to 1, and the details in words.
    pub fn measure(&mut self, progress: &Progress) -> (f64, String) {
        let (since, before) = self.measured;
        let passed = since.elapsed().as_secs_f64();
        if progress.phase != Phase::Running {
            self.measured = (Instant::now(), progress.bytes_done);
        } else if passed >= 0.5 {
            let now = progress.bytes_done.saturating_sub(before) as f64 / passed;
            self.speed = if self.speed == 0.0 { now } else { self.speed * 0.7 + now * 0.3 };
            self.measured = (Instant::now(), progress.bytes_done);
        }

        let left = progress.bytes_total.saturating_sub(progress.bytes_done);
        // Small files are limited by their number, large ones by their size.
        let part = |done: f64, all: f64| if all > 0.0 { (done / all).min(1.0) } else { 0.0 };
        let items = part(progress.items_done as f64, progress.items_total as f64);
        let bytes = part(progress.bytes_done as f64, progress.bytes_total as f64);
        let many = progress.bytes_total < progress.items_total as u64 * (1 << 20);

        let mut parts = Vec::new();
        match progress.phase {
            Phase::Paused => parts.push("Paused".to_string()),
            Phase::Waiting => parts.push("Waiting for your answer".to_string()),
            Phase::Running | Phase::Ended => {}
        }
        if progress.items_total > 1 {
            let all = format::items(progress.items_total);
            parts.push(format!("{} of {all}", progress.items_done));
        }
        if progress.bytes_total > 0 {
            let (done, all) = (progress.bytes_done, progress.bytes_total);
            parts.push(format!("{} of {}", format::size(done), format::size(all)));
        }
        if progress.phase == Phase::Running && self.speed > 1.0 && left > 0 && !many {
            parts.push(format!("{}/s", format::size(self.speed as u64)));
            let left = Duration::from_secs_f64((left as f64 / self.speed).min(1e6));
            parts.push(format::time_left(left));
        }
        (if many { items } else { bytes }, parts.join("  ·  "))
    }
}
