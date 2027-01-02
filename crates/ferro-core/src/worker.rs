//! The thread that does the work of one job.

use std::collections::{HashMap, HashSet};
use std::mem::{Discriminant, discriminant};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;

use crate::copy::{self, Note};
use crate::engine::{Config, Task};
use crate::error::{Error, Reason};
use crate::fsx::{self, Ident, Kind, Probe, Renamed};
use crate::job::{Answer, Cancelled, Event, ItemReport, Outcome, Question, Report, Shared};
use crate::journal::{JobState, Journal, NewStep, Op, StepState};
use crate::plan::{Action, FileInfo, Item, JobKind, Status};
use crate::sys::{self, Errno, Handle};
use crate::trash;

mod small_files;

/// Why work on an item stopped.
enum Halt {
    Cancelled,
    Journal(Error),
    /// The target has no space.
    Full,
    /// The source changed while it was read.
    Changed,
    Item(Reason),
}

impl From<Errno> for Halt {
    fn from(errno: Errno) -> Self {
        match errno {
            Errno::NOSPC | Errno::DQUOT => Self::Full,
            other => Self::Item(other.into()),
        }
    }
}

impl From<Cancelled> for Halt {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}

impl From<Error> for Halt {
    fn from(error: Error) -> Self {
        Self::Journal(error)
    }
}

impl From<Reason> for Halt {
    fn from(reason: Reason) -> Self {
        Self::Item(reason)
    }
}

type Work<T> = Result<T, Halt>;

/// Why the whole job stops before its last item.
enum End {
    Cancelled,
    Journal(Error),
}

impl From<Error> for End {
    fn from(error: Error) -> Self {
        Self::Journal(error)
    }
}

/// An item that was moved to trash.
struct Trashed {
    step: i64,
    original: PathBuf,
    stored: PathBuf,
    is_dir: bool,
}

/// What to do with a name that is in use.
enum Way {
    Use(PathBuf),
    Overwrite(Ident),
    Skip,
}

/// What connects a worker with the journal and with the caller of its job.
pub(crate) struct WorkerLinks {
    pub journal: Journal,
    pub shared: Arc<Shared>,
    pub events: Sender<Event>,
}

/// A finished item on its way to the target name.
struct Placement<'a> {
    index: usize,
    op: Op,
    from: &'a Path,
    ident: Ident,
    destination: Destination,
}

/// The name for an item, and the item there that may be replaced.
struct Destination {
    path: PathBuf,
    overwrite: Option<Ident>,
}

pub(crate) struct Worker {
    shared: Arc<Shared>,
    events: Sender<Event>,
    journal: Journal,
    probe: Probe,
    home_trash: PathBuf,
    id: i64,
    kind: JobKind,
    items: Vec<Item>,
    verify: Option<bool>,
    /// Folders that this job created, also before an interruption.
    created: HashSet<usize>,
    /// Items whose copy is in place although the item is not finished.
    placed: HashSet<usize>,
    notes: HashMap<usize, Vec<Note>>,
    reasons: HashMap<usize, Reason>,
    always: HashMap<Discriminant<Question>, Answer>,
    on_conflict: Option<Answer>,
    /// A name in use can belong to an item of the same job, so nothing may replace it.
    renames_many: bool,
    /// Folders whose items are in work.
    open: Vec<usize>,
    /// Small files that wait to be copied together.
    queue: Vec<usize>,
    /// Folders that only wait for files in the queue.
    complete: Vec<usize>,
    /// The disk cannot put a group of files in place, so every file is copied alone.
    copies_alone: bool,
    /// Bytes of the current item that are part of the progress.
    counted: u64,
    /// Whether the current temporary item was created by this job.
    temp_made: bool,
}

impl Worker {
    pub fn new(task: Task, config: &Config, links: WorkerLinks) -> Self {
        let Task { id, plan, options, known, .. } = task;
        Self {
            shared: links.shared,
            events: links.events,
            journal: links.journal,
            probe: config.probe.clone(),
            home_trash: config.home_trash.clone(),
            id,
            kind: plan.kind,
            items: plan.items,
            verify: options.verify,
            created: known.created,
            placed: known.placed,
            notes: HashMap::new(),
            reasons: HashMap::new(),
            always: HashMap::new(),
            on_conflict: options.on_conflict,
            renames_many: plan.kind == JobKind::Rename && plan.target.is_none(),
            open: Vec::new(),
            queue: Vec::new(),
            complete: Vec::new(),
            copies_alone: false,
            counted: 0,
            temp_made: false,
        }
    }

    pub fn run(&mut self) -> Report {
        let outcome = self.process_all_items();
        // A stopped job stays marked as running. Without its lock it looks like a crashed one, so
        // the next recovery compares it with the file system.
        let saved = match &outcome {
            Outcome::Finished => self.journal.finish_job(self.id, JobState::Finished),
            Outcome::Cancelled => self.journal.finish_job(self.id, JobState::Cancelled),
            Outcome::Stopped(_) => Ok(()),
        };
        let outcome = match saved {
            Ok(()) => outcome,
            Err(e) => Outcome::Stopped(e),
        };
        Report { outcome, items: self.item_reports() }
    }

    pub fn item_reports(&mut self) -> Vec<ItemReport> {
        let mut reports = Vec::with_capacity(self.items.len());
        for (index, item) in self.items.iter().enumerate() {
            let earlier = || item.reason.clone().map(Reason::System);
            reports.push(ItemReport {
                source: item.source.clone(),
                target: item.placed.clone().or_else(|| item.target.clone()),
                status: item.status,
                reason: self.reasons.get(&index).cloned().or_else(earlier),
                notes: self.notes.remove(&index).unwrap_or_default(),
            });
        }
        reports
    }

    fn process_all_items(&mut self) -> Outcome {
        let cancelled = match self.work_through_items() {
            Ok(()) => false,
            Err(End::Cancelled) => true,
            Err(End::Journal(e)) => return Outcome::Stopped(e),
        };
        if cancelled {
            self.queue.clear();
            // Open folders are closed first: they get their permissions even if items are missing.
            for index in 0..self.items.len() {
                let is_open = self.open.contains(&index) || self.complete.contains(&index);
                if self.items[index].status == Status::Pending && !is_open {
                    self.set_status(index, Status::Skipped, Some(Reason::Cancelled));
                }
            }
        }
        let closed =
            self.leave_complete_folders().and_then(|()| self.close_folders(self.items.len()));
        match closed {
            Err(e) => Outcome::Stopped(e),
            Ok(()) if cancelled => Outcome::Cancelled,
            Ok(()) => Outcome::Finished,
        }
    }

    fn work_through_items(&mut self) -> Result<(), End> {
        for index in 0..self.items.len() {
            self.close_folders(index)?;
            if self.items[index].status != Status::Pending {
                continue;
            }
            if self.is_small_copy(index) {
                self.queue_small_copy(index)?;
                continue;
            }
            // New folders do not depend on the waiting files, everything else can.
            if self.items[index].action != Action::Folder {
                self.finish_queue()?;
            }
            self.finish_item(index)?;
        }
        self.finish_queue()
    }

    /// Works on one item until its result is known.
    fn finish_item(&mut self, index: usize) -> Result<(), End> {
        self.shared.update(|p| p.current.clone_from(&self.items[index].source));
        self.counted = 0;
        match self.attempt(index) {
            Ok(()) => {}
            Err(Halt::Journal(e)) => return Err(End::Journal(e)),
            Err(Halt::Cancelled) => return Err(End::Cancelled),
            Err(Halt::Item(reason)) => self.mark_not_done(index, reason),
            Err(Halt::Full) => self.mark_not_done(index, Reason::Full),
            Err(Halt::Changed) => self.mark_not_done(index, Reason::Changed),
        }
        Ok(())
    }

    fn set_status(&mut self, index: usize, status: Status, reason: Option<Reason>) {
        self.items[index].status = status;
        self.journal.set_item_status(index, status, reason.as_ref().map(ToString::to_string));
        if let Some(reason) = reason {
            self.reasons.insert(index, reason);
        }
        self.shared.update(|p| p.items_done += 1);
    }

    /// Records why an item was not done. Items inside a folder that was not done are left out too.
    fn mark_not_done(&mut self, index: usize, reason: Reason) {
        let chosen = matches!(reason, Reason::Chosen | Reason::Special | Reason::NotEmpty);
        let undo = self.kind == JobKind::Undo && matches!(reason, Reason::Changed | Reason::Exists);
        let status = if chosen || undo { Status::Skipped } else { Status::Failed };
        self.set_status(index, status, Some(reason));
        // Bytes that will not be copied still count as handled.
        let left = self.items[index].bytes().saturating_sub(self.counted);
        self.shared.update(|p| p.bytes_done += left);
        for inner in index + 1..self.items[index].end {
            if self.items[inner].status == Status::Pending {
                let bytes = self.items[inner].bytes();
                self.set_status(inner, Status::Skipped, Some(Reason::Parent));
                self.shared.update(|p| p.bytes_done += bytes);
            }
        }
    }

    fn mark_done(&mut self, index: usize) {
        self.set_status(index, Status::Done, None);
    }

    /// Works on an item until it is finished or the caller gives it up. A full disk and a changed
    /// source are questions, not failures.
    fn attempt(&mut self, index: usize) -> Work<()> {
        loop {
            match self.process_item(index) {
                Err(Halt::Full) => {
                    let path =
                        self.planned_target(index).unwrap_or(self.items[index].source.clone());
                    if self.ask(Question::DiskFull(path))? == Answer::Skip {
                        return Err(Halt::Full);
                    }
                }
                Err(Halt::Changed) => {
                    let path = self.items[index].source.clone();
                    if self.ask(Question::SourceChanged(path.clone()))? == Answer::Skip {
                        return Err(Halt::Changed);
                    }
                    self.items[index].ident = fsx::read_ident_of_path(&path)?;
                }
                other => return other,
            }
            let counted = std::mem::take(&mut self.counted);
            self.shared.update(|p| p.bytes_done -= counted.min(p.bytes_done));
        }
    }

    fn process_item(&mut self, index: usize) -> Work<()> {
        self.shared.wait_while_paused()?;
        match self.items[index].action {
            Action::Copy => self.copy_item(index),
            Action::Folder => self.enter_folder(index),
            Action::Rename => self.rename_item(index),
            Action::Restore => self.restore_item(index),
            Action::NewFolder => self.create_new_folder(index),
            Action::Special => Err(Reason::Special.into()),
            Action::Trash => {
                let (path, ident) = (self.items[index].source.clone(), self.items[index].ident);
                self.check_unchanged(index)?;
                self.move_to_trash(index, &path, &ident)?;
                self.mark_done(index);
                Ok(())
            }
            Action::Delete | Action::Tidy => {
                self.check_unchanged(index)?;
                if self.items[index].ident.is_dir() {
                    self.open.push(index);
                    return Ok(());
                }
                self.remove_source(index)?;
                self.mark_done(index);
                Ok(())
            }
        }
    }

    /// Compares an item with the plan before it is touched.
    fn check_unchanged(&self, index: usize) -> Work<()> {
        let item = &self.items[index];
        let now = fsx::read_ident_of_path(&item.source)?;
        if item.ident.unchanged(&now) { Ok(()) } else { Err(Reason::Changed.into()) }
    }

    /// The target path, inside the real place of its folder.
    fn planned_target(&self, index: usize) -> Work<PathBuf> {
        let item = &self.items[index];
        let planned = item.target.as_ref().ok_or(Errno::INVAL)?;
        let folder = item.parent.and_then(|parent| self.items[parent].placed.as_ref());
        Ok(match (folder, planned.file_name()) {
            (Some(folder), Some(name)) => folder.join(name),
            _ => planned.clone(),
        })
    }

    fn ask(&mut self, question: Question) -> Work<Answer> {
        let kind = discriminant(&question);
        if let Some(answer) = self.always.get(&kind) {
            return Ok(*answer);
        }
        let (answer, always) = self.shared.ask(&self.events, question)?;
        if always {
            self.always.insert(kind, answer);
        }
        Ok(answer)
    }

    /// Finds the name for an item, and asks if it is in use.
    fn choose_destination(&mut self, index: usize) -> Work<Destination> {
        let path = self.planned_target(index)?;
        if sys::is_case_change(&self.items[index].source, &path) {
            return Ok(Destination { path, overwrite: None });
        }
        let Some(existing) = fsx::find_ident(&path)? else {
            return Ok(Destination { path, overwrite: None });
        };
        match self.decide_conflict(index, &path, &existing)? {
            Way::Use(path) => Ok(Destination { path, overwrite: None }),
            Way::Overwrite(old) => Ok(Destination { path, overwrite: Some(old) }),
            Way::Skip => Err(Reason::Chosen.into()),
        }
    }

    fn decide_conflict(&mut self, index: usize, target: &Path, existing: &Ident) -> Work<Way> {
        if self.renames_many {
            return Err(Reason::Exists.into());
        }
        let item = &self.items[index];
        let (source, is_dir) = (item.source.clone(), item.ident.is_dir());
        let answer = match self.on_conflict {
            Some(answer) => answer,
            None => {
                let source_info = FileInfo::from(&item.ident);
                self.ask(Question::Conflict {
                    source: source.clone(),
                    target: target.to_path_buf(),
                    source_info,
                    target_info: FileInfo::from(existing),
                })?
            }
        };
        match answer {
            Answer::KeepBoth => Ok(Way::Use(fsx::free_name(target, is_dir)?)),
            // The item in the way contains the source, so it must stay where it is.
            Answer::Overwrite if sys::is_at_or_below(&source, target) => Err(Reason::Exists.into()),
            Answer::Overwrite => Ok(Way::Overwrite(*existing)),
            _ if self.kind == JobKind::Undo => Err(Reason::Exists.into()),
            _ => Ok(Way::Skip),
        }
    }

    // ----- Copy -----

    fn copy_item(&mut self, index: usize) -> Work<()> {
        if !self.placed.contains(&index) {
            self.copy_into_place(index)?;
            self.placed.insert(index);
        }
        if self.items[index].remove_source {
            self.remove_source(index)?;
        }
        self.note_hard_link(index);
        self.mark_done(index);
        Ok(())
    }

    fn note_hard_link(&mut self, index: usize) {
        if self.items[index].ident.links > 1 && !self.items[index].remove_source {
            self.notes.entry(index).or_default().push(Note::HardLink);
        }
    }

    fn temporary_path(&self, index: usize, folder: &Path) -> PathBuf {
        folder.join(format!(".ferro-{:x}-{index}.part", self.id))
    }

    fn copy_into_place(&mut self, index: usize) -> Work<()> {
        self.check_unchanged(index)?;
        let destination = self.choose_destination(index)?;
        let folder = destination.path.parent().ok_or(Errno::INVAL)?;
        let temp = self.temporary_path(index, folder);
        let step = self.journal.store_intended_step(
            self.id,
            NewStep { item: index, op: Op::Temp, a: &temp, b: None, ident: None },
        )?;
        self.temp_made = false;
        self.probe.hit("temp.intended", &temp)?;
        let result = self.fill_temporary_item(index, &temp).and_then(|ident| {
            self.place_item(Placement { index, op: Op::Place, from: &temp, ident, destination })
        });
        // A temporary name that existed before is not ours to remove.
        if result.is_err() && self.temp_made {
            // Recovery takes a missing temporary item for a finished rename, so the journal has to
            // know first that the rename did not happen.
            self.journal.write_waiting_facts(self.id)?;
            let _ = fsx::remove_temporary(&temp);
        }
        self.journal.set_step_state(step, StepState::Reversed);
        result
    }

    fn fill_temporary_item(&mut self, index: usize, temp: &Path) -> Work<Ident> {
        let planned = self.items[index].ident;
        let (from_dir, name) = fsx::open_parent(&self.items[index].source)?;
        let (to_dir, temp_name) = fsx::open_parent(temp)?;
        if planned.kind() == Kind::Link {
            copy::copy_link(
                &from_dir,
                name,
                &to_dir,
                temp_name,
                (planned.mtime_s, planned.mtime_ns),
            )?;
            self.temp_made = true;
            sys::flush_dir(&to_dir)?;
            return Ok(sys::read_ident_at(&to_dir, temp_name)?);
        }

        let (source, file) = self.write_temporary_file(index, temp)?;
        sys::flush(&file)?;
        self.probe.hit("temp.flushed", temp)?;
        if self.verify.unwrap_or(self.items[index].remove_source) {
            self.check_same_content(&source, &file, planned.size)?;
        }
        self.read_ident_of_copy(index, &file)
    }

    fn read_ident_of_copy(&self, index: usize, file: &Handle) -> Work<Ident> {
        let ident = sys::read_ident(file)?;
        if ident.size == self.items[index].ident.size {
            Ok(ident)
        } else {
            Err(Reason::Checksum.into())
        }
    }

    /// Copies content and details, but does not wait for the disk. Returns the source and the copy.
    fn write_temporary_file(&mut self, index: usize, temp: &Path) -> Work<(Handle, Handle)> {
        let planned = self.items[index].ident;
        let (from_dir, name) = fsx::open_parent(&self.items[index].source)?;
        let (to_dir, temp_name) = fsx::open_parent(temp)?;
        let source = sys::open_read(&from_dir, name)?;
        if !planned.unchanged(&sys::read_ident(&source)?) {
            return Err(Reason::Changed.into());
        }
        let file = sys::create_file(&to_dir, temp_name)?;
        self.temp_made = true;
        self.probe.hit("temp.created", temp)?;
        let shared = Arc::clone(&self.shared);
        let mut counted = 0;
        let copied = copy::copy_content(&self.probe, temp, &source, &file, planned.size, |bytes| {
            counted += bytes;
            shared.update(|p| p.bytes_done += bytes);
            shared.wait_while_paused().map_err(Halt::from)
        });
        self.counted = counted;
        copied?;
        self.probe.hit("temp.written", temp)?;

        // The name and the open file must both still be the planned item.
        let still_same = |ident: Ident| planned.unchanged(&ident);
        if !still_same(sys::read_ident(&source)?)
            || !sys::read_ident_at(&from_dir, name).is_ok_and(still_same)
        {
            return Err(Halt::Changed);
        }
        let moving = self.items[index].remove_source;
        let mut notes = copy::copy_details(&self.probe, temp, &source, &file, moving)?;
        let known = self.notes.entry(index).or_default();
        known.clear();
        known.append(&mut notes);
        Ok((source, file))
    }

    fn check_same_content(&self, source: &Handle, copy: &Handle, size: u64) -> Work<()> {
        let tick = || self.shared.wait_while_paused().map_err(Halt::from);
        match copy::has_same_content(source, copy, size, tick)? {
            true => Ok(()),
            false => Err(Reason::Checksum.into()),
        }
    }

    // ----- Putting an item in place -----

    /// Gives an item its final name and never replaces another one without a decision.
    fn place_item(&mut self, placement: Placement) -> Work<()> {
        let mut trashed = Vec::new();
        let result = self.try_to_place_item(placement, &mut trashed);
        if result.is_err() {
            self.restore_trashed_items(trashed);
        }
        result
    }

    /// The new item did not take the name, so the old one gets it back.
    fn restore_trashed_items(&mut self, trashed: Vec<Trashed>) {
        for Trashed { step, original, stored, is_dir } in trashed {
            let renamed =
                fsx::rename_without_replacing(&self.probe, &stored, &original, is_dir, false);
            if let Ok(Renamed::Done) = renamed {
                let _ = trash::remove_info(&stored, None);
                self.journal.set_step_state(step, StepState::Reversed);
            }
        }
    }

    fn try_to_place_item(&mut self, placement: Placement, trashed: &mut Vec<Trashed>) -> Work<()> {
        let Placement { index, op, from, ident, destination } = placement;
        let Destination { path: mut target, mut overwrite } = destination;
        let is_dir = ident.is_dir();
        let mut reserve = false;
        loop {
            let replace = match overwrite.take() {
                Some(old) => self.move_old_item_away(index, &target, &old, is_dir, trashed)?,
                None => false,
            };
            self.shared.wait_while_paused()?;
            let step = self.journal.store_intended_step(
                self.id,
                NewStep { item: index, op, a: from, b: Some(&target), ident: Some(&ident) },
            )?;
            self.probe.hit("place.intended", &target)?;
            let renamed = if replace {
                self.replace_permanently(from, &target)
            } else {
                fsx::rename_without_replacing(&self.probe, from, &target, is_dir, reserve)
            };
            if let Ok(Renamed::Done) = renamed {
                self.journal.set_step_state(step, StepState::Done);
                self.journal.set_final_path(index, &target);
                self.items[index].placed = Some(target);
                let _ = self.probe.hit("place.done", from);
                return Ok(());
            }
            self.journal.set_step_state(step, StepState::Reversed);
            if let Renamed::NoSafeWay = renamed? {
                if self.ask(Question::NoSafeRename(target.clone()))? == Answer::Skip {
                    return Err(Reason::Chosen.into());
                }
                reserve = true;
            } else if let Some(existing) = fsx::find_ident(&target)? {
                // Another program took the name in the meantime.
                match self.decide_conflict(index, &target, &existing)? {
                    Way::Use(path) => target = path,
                    Way::Overwrite(old) => overwrite = Some(old),
                    Way::Skip => return Err(Reason::Chosen.into()),
                }
            }
        }
    }

    /// Moves the item that will be overwritten to trash. Without a trash the person decides.
    /// Returns whether the item is still there and may be replaced for good.
    fn move_old_item_away(
        &mut self,
        index: usize,
        target: &Path,
        old: &Ident,
        new_is_dir: bool,
        trashed: &mut Vec<Trashed>,
    ) -> Work<bool> {
        // The decision was about this item. If it changed since, it is asked again.
        let is_still_there =
            || Ok::<_, Errno>(fsx::find_ident(target)?.is_some_and(|now| old.unchanged(&now)));
        if !is_still_there()? {
            return Ok(false);
        }
        match self.move_to_trash(index, target, old) {
            Ok(old) => {
                trashed.push(old);
                Ok(false)
            }
            Err(Halt::Item(Reason::TrashUnavailable)) => {
                let question = Question::TrashUnavailable(target.to_path_buf());
                if self.ask(question)? == Answer::Skip {
                    return Err(Reason::Chosen.into());
                }
                if new_is_dir || old.is_dir() {
                    return Err(Reason::TrashUnavailable.into());
                }
                Ok(is_still_there()?)
            }
            Err(other) => Err(other),
        }
    }

    /// Replaces a file without trash, after the caller confirmed it.
    fn replace_permanently(&self, from: &Path, target: &Path) -> fsx::Io<Renamed> {
        let (old_dir, old) = fsx::open_parent(from)?;
        let (new_dir, new) = fsx::open_parent(target)?;
        sys::rename_over(&old_dir, old, &new_dir, new)?;
        fsx::flush_both_folders(&new_dir, &old_dir)?;
        Ok(Renamed::Done)
    }

    /// Moves an item to trash.
    fn move_to_trash(&mut self, index: usize, path: &Path, ident: &Ident) -> Work<Trashed> {
        let trash = trash::find_trash(&self.probe, &self.home_trash, path)?;
        let time = self.journal.local_time()?;
        let mut number = 1;
        loop {
            let (stored, used) = trash.free_place(path, number)?;
            number = used + 1;
            let step = self.journal.store_intended_step(
                self.id,
                NewStep {
                    item: index,
                    op: Op::Trash,
                    a: path,
                    b: Some(&stored),
                    ident: Some(ident),
                },
            )?;
            self.probe.hit("trash.intended", path)?;
            if let Err(e) = trash.write_info(path, &stored, &time) {
                self.journal.set_step_state(step, StepState::Reversed);
                if e == Errno::EXIST {
                    continue;
                }
                return Err(e.into());
            }
            self.probe.hit("trash.info", path)?;
            let renamed = self.probe.hit("trash.rename", path).and_then(|()| {
                fsx::rename_without_replacing(&self.probe, path, &stored, ident.is_dir(), true)
            });
            if let Ok(Renamed::Done) = renamed {
                self.journal.set_step_state(step, StepState::Done);
                let _ = self.probe.hit("trash.done", path);
                let original = path.to_path_buf();
                return Ok(Trashed { step, original, stored, is_dir: ident.is_dir() });
            }
            let _ = trash::remove_info(&stored, None);
            self.journal.set_step_state(step, StepState::Reversed);
            match renamed {
                Err(Errno::XDEV) => return Err(Reason::TrashUnavailable.into()),
                Err(e) => return Err(e.into()),
                Ok(_) => {}
            }
        }
    }

    /// Removes the source of a finished move, or an item of a permanent delete.
    fn remove_source(&mut self, index: usize) -> Work<()> {
        self.check_unchanged(index)?;
        let (path, ident) = (self.items[index].source.clone(), self.items[index].ident);
        let step = self.journal.store_intended_step(
            self.id,
            NewStep { item: index, op: Op::Remove, a: &path, b: None, ident: Some(&ident) },
        )?;
        self.probe.hit("remove.intended", &path)?;
        let (dir, name) = fsx::open_parent(&path)?;
        if let Err(e) = sys::remove_at(&dir, name, ident.is_dir()) {
            self.journal.set_step_state(step, StepState::Reversed);
            return Err(e.into());
        }
        sys::flush_dir(&dir)?;
        self.journal.set_step_state(step, StepState::Done);
        let _ = self.probe.hit("remove.done", &path);
        Ok(())
    }

    // ----- Rename and restore -----

    fn rename_item(&mut self, index: usize) -> Work<()> {
        self.check_unchanged(index)?;
        let (source, ident) = (self.items[index].source.clone(), self.items[index].ident);
        let destination = self.choose_destination(index)?;
        let placement = Placement { index, op: Op::Rename, from: &source, ident, destination };
        match self.place_item(placement) {
            // The plan saw one file system, but the kernel sees two.
            Err(Halt::Item(Reason::OtherDisk)) if !ident.is_dir() => {
                self.items[index].remove_source = true;
                self.copy_item(index)
            }
            other => {
                other?;
                self.mark_done(index);
                Ok(())
            }
        }
    }

    fn restore_item(&mut self, index: usize) -> Work<()> {
        self.check_unchanged(index)?;
        let (stored, ident) = (self.items[index].source.clone(), self.items[index].ident);
        fsx::make_dirs(self.planned_target(index)?.parent().ok_or(Errno::INVAL)?)?;
        let destination = self.choose_destination(index)?;
        self.place_item(Placement { index, op: Op::Restore, from: &stored, ident, destination })?;
        let _ = trash::remove_info(&stored, None);
        self.mark_done(index);
        Ok(())
    }

    // ----- Folders -----

    fn enter_folder(&mut self, index: usize) -> Work<()> {
        self.check_unchanged(index)?;
        // Without read permission the content is unknown, so an empty copy would be a lie.
        let (dir, name) = fsx::open_parent(&self.items[index].source)?;
        sys::open_read(&dir, name)?;
        let mut target = match &self.items[index].placed {
            Some(placed) => placed.clone(),
            None => self.planned_target(index)?,
        };
        let mut trashed = Vec::new();
        let result = self.make_folder(index, &mut target, &mut trashed);
        if let Err(halt) = result {
            self.restore_trashed_items(trashed);
            return Err(halt);
        }
        self.journal.set_final_path(index, &target);
        self.items[index].placed = Some(target);
        self.open.push(index);
        Ok(())
    }

    /// The person's folder. It gets the usual permissions at once.
    fn create_new_folder(&mut self, index: usize) -> Work<()> {
        let path = self.planned_target(index)?;
        if !self.created.contains(&index) {
            self.create_folder(index, &path, false)?;
        }
        self.journal.set_final_path(index, &path);
        self.items[index].placed = Some(path);
        self.mark_done(index);
        Ok(())
    }

    fn create_folder(&mut self, index: usize, path: &Path, private: bool) -> Work<()> {
        let step = self.journal.store_intended_step(
            self.id,
            NewStep { item: index, op: Op::Folder, a: path, b: None, ident: None },
        )?;
        self.probe.hit("folder.intended", path)?;
        let (dir, name) = fsx::open_parent(path)?;
        if let Err(e) = sys::make_dir(&dir, name, private) {
            self.journal.set_step_state(step, StepState::Reversed);
            return Err(e.into());
        }
        sys::flush_dir(&dir)?;
        self.journal.set_created_folder(step, sys::read_ident_at(&dir, name)?);
        self.created.insert(index);
        let _ = self.probe.hit("folder.created", path);
        Ok(())
    }

    fn make_folder(
        &mut self,
        index: usize,
        target: &mut PathBuf,
        trashed: &mut Vec<Trashed>,
    ) -> Work<()> {
        loop {
            match fsx::find_ident(target)? {
                None => match self.create_folder(index, target, true) {
                    // Another program was faster, so the name is looked at again.
                    Err(Halt::Item(Reason::Exists)) => {}
                    other => return other,
                },
                Some(existing) if existing.is_dir() => return Ok(()),
                Some(existing) => match self.decide_conflict(index, target, &existing)? {
                    Way::Use(path) => *target = path,
                    Way::Overwrite(old) => {
                        let old = self.move_to_trash(index, target, &old)?;
                        trashed.push(old);
                    }
                    Way::Skip => return Err(Reason::Chosen.into()),
                },
            }
        }
    }

    /// Finishes every open folder that does not contain the item `next`.
    fn close_folders(&mut self, next: usize) -> Result<(), Error> {
        while let Some(&index) = self.open.last() {
            if next < self.items[index].end {
                break;
            }
            self.open.pop();
            if self.queue.is_empty() {
                self.finish_folder(index)?;
            } else {
                self.complete.push(index);
            }
        }
        Ok(())
    }

    /// Finishes the folders that waited for the queue, inner ones first.
    fn leave_complete_folders(&mut self) -> Result<(), Error> {
        for index in std::mem::take(&mut self.complete) {
            self.finish_folder(index)?;
        }
        Ok(())
    }

    fn finish_folder(&mut self, index: usize) -> Result<(), Error> {
        match self.leave_folder(index) {
            Ok(()) => self.mark_done(index),
            Err(Halt::Journal(e)) => return Err(e),
            Err(Halt::Item(reason)) => self.mark_not_done(index, reason),
            Err(Halt::Full) => self.mark_not_done(index, Reason::Full),
            Err(Halt::Changed) => self.mark_not_done(index, Reason::Changed),
            Err(Halt::Cancelled) => self.mark_not_done(index, Reason::Cancelled),
        }
        Ok(())
    }

    fn leave_folder(&mut self, index: usize) -> Work<()> {
        let item = &self.items[index];
        if matches!(item.action, Action::Delete | Action::Tidy) {
            return self.remove_source(index);
        }
        let (ident, moving) = (item.ident, item.remove_source);
        if let (true, Some(placed)) = (self.created.contains(&index), item.placed.clone()) {
            let (from_dir, name) = fsx::open_parent(&item.source)?;
            let source = sys::open_read(&from_dir, name)?;
            let (to_dir, name) = fsx::open_parent(&placed)?;
            let target = sys::open_folder_to_change(&to_dir, name)?;
            if self.kind != JobKind::Undo || moving {
                let notes = copy::copy_details(&self.probe, &placed, &source, &target, moving)?;
                self.notes.entry(index).or_default().extend(notes);
            }
            if self.kind == JobKind::Undo {
                copy::set_folder_details(&target, ident.mode, (ident.mtime_s, ident.mtime_ns));
            }
            sys::flush_folder(&target)?;
        }
        if moving {
            self.remove_source(index)?;
        }
        Ok(())
    }
}
