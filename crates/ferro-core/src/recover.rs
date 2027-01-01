//! Finding the truth after a crash.
//!
//! The journal says what a job was about to do. The file system says what really happened. Every
//! step here can be repeated, so a second recovery after a killed one ends the same way.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::error::{Error, Reason};
use crate::fsx::{self, Ident, Probe, Renamed};
use crate::journal::{JobState, Journal, Op, Step, StepState};
use crate::plan::{Action, Item, Status};
use crate::sys;
use crate::trash;

/// What an interrupted job already did, for continuing it.
#[derive(Debug, Default)]
pub(crate) struct Known {
    /// Folder items that the job created.
    pub created: HashSet<usize>,
    /// Copies that are in place while the source still exists.
    pub placed: HashSet<usize>,
}

fn is_still_at(path: &Path, ident: Option<&Ident>) -> bool {
    let now = fsx::find_ident(path).ok().flatten();
    now.is_some_and(|now| ident.is_none_or(|ident| ident.unchanged(&now)))
}

fn exists(path: &Path) -> bool {
    is_still_at(path, None)
}

/// An item that is still at `from` was not renamed. Without exclusive rename it can have both
/// names for a moment; then only the old name is removed.
fn was_renamed(from: &Path, to: &Path, ident: Option<&Ident>) -> bool {
    if let Some(happened) = fsx::find_result_of_case_change(from, to) {
        return happened;
    }
    let (old, new) = (fsx::find_ident(from).ok().flatten(), fsx::find_ident(to).ok().flatten());
    match (old, new) {
        (Some(old), Some(new)) if old.same_object(&new) && !old.is_dir() => {
            fsx::remove(from, false).is_ok()
        }
        (Some(old), _) => !ident.is_none_or(|ident| ident.unchanged(&old)),
        (None, _) => true,
    }
}

/// A path of an unfinished item whose disk is not connected. Its items would look removed, so the
/// job has to wait for the disk.
pub(crate) fn find_path_on_missing_disk(
    journal: &Journal,
    job: i64,
) -> Result<Option<PathBuf>, Error> {
    let items = journal.read_items(job)?.into_iter();
    let pending = items.filter(|item| item.status == Status::Pending);
    let mut paths = pending.flat_map(|item| [Some(item.source), item.target]).flatten();
    Ok(paths.find(|path| !sys::is_disk_present(path)))
}

/// Brings the journal and the file system of a dead job together and marks it as interrupted.
pub(crate) fn recover(journal: &mut Journal, probe: &Probe, job: i64) -> Result<(), Error> {
    let items = journal.read_items(job)?;
    let steps = journal.read_steps(job)?;
    let mut at = 0;
    while at < steps.len() {
        let item = steps[at].item;
        let end = at + steps[at..].iter().take_while(|step| step.item == item).count();
        if items.get(item).is_some_and(|item| item.status == Status::Pending) {
            let interrupted =
                InterruptedItem { index: item, item: &items[item], steps: &steps[at..end] };
            interrupted.settle_and_clean_up(journal, probe, job)?;
        }
        at = end;
    }
    journal.write_waiting_facts(job)?;
    journal.set_job_state(job, JobState::Interrupted)
}

/// One item that was in work when the process died.
struct InterruptedItem<'a> {
    index: usize,
    item: &'a Item,
    steps: &'a [Step],
}

impl InterruptedItem<'_> {
    /// Finds out what really happened to the item, saves that, and then cleans up.
    fn settle_and_clean_up(
        &self,
        journal: &mut Journal,
        probe: &Probe,
        job: i64,
    ) -> Result<(), Error> {
        let mut in_place = false;
        let mut old_items = Vec::new();
        // Temporary items are handled below, once it is clear whether the item is in place.
        for step in self.open_steps().filter(|step| step.op != Op::Temp) {
            let Some(happened) = self.check_step(journal, step) else { continue };
            in_place |= happened && is_placing(step.op);
            if step.op == Op::Trash && self.item.action != Action::Trash {
                let is_stored = step.b.as_deref().is_some_and(exists);
                old_items.extend((happened || is_stored).then_some(step));
            }
            journal.set_step_state(
                step.id,
                if happened { StepState::Done } else { StepState::Reversed },
            );
            if happened && self.is_last(step.op) {
                journal.set_item_status(self.index, Status::Done, None);
            }
        }

        // The findings are saved before anything is cleaned up. The missing temporary item would
        // otherwise look like a finished rename to a second recovery.
        journal.write_waiting_facts(job)?;
        let saved = probe.hit("recover.saved", &self.item.source);
        saved.map_err(|e| Error::Journal(sys::describe(e)))?;

        if !in_place {
            self.put_back(&old_items, journal, probe);
        }
        self.remove_temporary_items(journal, probe);
        Ok(())
    }

    fn open_steps(&self) -> impl Iterator<Item = &Step> {
        self.steps.iter().filter(|step| step.state != StepState::Reversed)
    }

    /// Whether a step happened, or nothing if the journal was already brought up to date.
    fn check_step(&self, journal: &mut Journal, step: &Step) -> Option<bool> {
        let (ident, is_done) = (step.ident.as_ref(), step.state == StepState::Done);
        let target = step.b.as_deref().unwrap_or(Path::new(""));
        Some(match step.op {
            Op::Temp => return None,
            Op::Place | Op::Rename | Op::Restore => {
                let happened = is_done || was_renamed(&step.a, target, ident);
                if happened {
                    journal.set_final_path(self.index, target);
                    if step.op == Op::Restore {
                        let _ = trash::remove_info(&step.a, None);
                    }
                }
                happened
            }
            Op::Trash => {
                let happened = is_done || (!is_still_at(&step.a, ident) && exists(target));
                if !happened && !exists(target) {
                    let _ = trash::remove_info(target, Some(&step.a));
                }
                happened
            }
            Op::Folder => {
                let is_whole_job = self.item.action == Action::NewFolder;
                if !is_done && let Some(found) = find_own_empty_folder(&step.a, !is_whole_job) {
                    journal.set_created_folder(step.id, found);
                    journal.set_final_path(self.index, &step.a);
                    if !is_whole_job {
                        return None;
                    }
                    true
                } else {
                    is_done
                }
            }
            Op::Remove => is_done || !exists(&step.a),
        })
    }

    /// Whether the item is finished after a step of this kind.
    fn is_last(&self, op: Op) -> bool {
        match op {
            Op::Remove => true,
            Op::Trash => self.item.action == Action::Trash,
            Op::Place | Op::Rename | Op::Restore => !self.item.remove_source,
            Op::Folder => self.item.action == Action::NewFolder,
            Op::Temp => false,
        }
    }

    /// The new item never took the name, so the old one gets it back.
    fn put_back(&self, old_items: &[&Step], journal: &mut Journal, probe: &Probe) {
        let is_made = |step: &Step| step.op == Op::Folder && step.state == StepState::Done;
        if self.steps.iter().any(is_made) {
            return;
        }
        for step in old_items {
            let Some(stored) = step.b.as_deref() else { continue };
            let is_dir = step.ident.is_some_and(|ident| ident.is_dir());
            let renamed = fsx::rename_without_replacing(probe, stored, &step.a, is_dir, false);
            let is_back = matches!(renamed, Ok(Renamed::Done))
                || (!exists(stored) && is_still_at(&step.a, step.ident.as_ref()));
            if is_back {
                let _ = probe.hit("recover.old_item", &step.a);
                let _ = trash::remove_info(stored, None);
                journal.set_step_state(step.id, StepState::Reversed);
            }
        }
    }

    fn remove_temporary_items(&self, journal: &mut Journal, probe: &Probe) {
        for step in self.open_steps().filter(|step| step.op == Op::Temp) {
            let _ = probe.hit("recover.temp", &step.a);
            let _ = fsx::remove_temporary(&step.a);
            let _ = probe.hit("recover.temp_removed", &step.a);
            journal.set_step_state(step.id, StepState::Reversed);
        }
    }
}

/// Steps that give an item its final name.
fn is_placing(op: Op) -> bool {
    matches!(op, Op::Place | Op::Rename | Op::Restore)
}

/// A new folder is empty, and private while a copy fills it. Another one that has the name is only
/// merged into.
fn find_own_empty_folder(path: &Path, private: bool) -> Option<Ident> {
    fsx::find_ident(path).ok().flatten().filter(|found| {
        found.is_dir()
            && (!private || sys::is_private_folder(found))
            && sys::list_names(path).is_ok_and(|names| names.is_empty())
    })
}

/// Reads what is needed to continue an interrupted job.
pub(crate) fn find_finished_work(items: &[Item], steps: &[Step]) -> Known {
    let mut known = Known::default();
    for step in steps.iter().filter(|step| step.state == StepState::Done) {
        let pending = items.get(step.item).is_some_and(|item| item.status == Status::Pending);
        match step.op {
            Op::Folder if pending => {
                known.created.insert(step.item);
            }
            Op::Place if pending => {
                known.placed.insert(step.item);
            }
            _ => {}
        }
    }
    known
}

/// Marks everything that is left as not done, when the caller gives an interrupted job up.
pub(crate) fn mark_rest_as_skipped(journal: &mut Journal, job: i64) -> Result<(), Error> {
    for (index, item) in journal.read_items(job)?.iter().enumerate() {
        if item.status == Status::Pending {
            journal.set_item_status(index, Status::Skipped, Some(Reason::Cancelled.to_string()));
        }
    }
    journal.finish_job(job, JobState::Cancelled)
}
