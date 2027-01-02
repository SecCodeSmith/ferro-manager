//! Copying many small files together.
//!
//! The steps of one file are the same as for a file that is copied alone, and they have the same
//! order: intention in the journal, temporary file, flush, intention, rename. But each of them is
//! done for the whole group before the next one starts, so the disk is flushed a few times for a
//! group and not a few times for every file.
//!
//! This is only the fast way. A file with any difficulty, such as a name in use, a changed source or
//! a full disk, leaves the group. It is copied alone afterwards, and that way knows what to ask.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::{End, Halt, Work, Worker};
use crate::fsx::{self, Ident, Kind, Renamed};
use crate::journal::{NewStep, Op, StepState};
use crate::plan::{Action, Status};
use crate::sys::{self, Errno, Handle};

/// Larger files gain little from a group.
const SMALL: u64 = 1 << 20;
/// Cancel and pause wait for the flush of a group, so it must not hold too much. Every file of a
/// group is open, and a process may usually open 1,024.
const MOST_FILES: usize = 256;
const MOST_BYTES: u64 = crate::copy::FLUSH_EVERY;
/// A few files are as fast alone.
const FEWEST_FILES: usize = 8;

/// One file of a group.
struct SmallCopy {
    index: usize,
    temp: PathBuf,
    target: PathBuf,
    temp_step: i64,
    place_step: i64,
    /// The temporary file was created by this job.
    is_made: bool,
    /// Bytes that are part of the progress.
    counted: u64,
}

/// A temporary file with all content and details, and what it looks like once it is flushed.
struct Written {
    copy: SmallCopy,
    file: Handle,
}

impl Worker {
    pub(super) fn is_small_copy(&self, index: usize) -> bool {
        let item = &self.items[index];
        item.action == Action::Copy
            && !item.remove_source
            && item.ident.kind() == Kind::File
            && item.ident.size <= SMALL
            && self.verify != Some(true)
            && !self.copies_alone
            && !self.placed.contains(&index)
    }

    pub(super) fn queue_small_copy(&mut self, index: usize) -> Result<(), End> {
        self.queue.push(index);
        let bytes: u64 = self.queue.iter().map(|index| self.items[*index].ident.size).sum();
        if self.queue.len() >= MOST_FILES || bytes >= MOST_BYTES {
            self.finish_queue()?;
        }
        Ok(())
    }

    /// Copies all waiting files, and then finishes the folders that waited for them.
    pub(super) fn finish_queue(&mut self) -> Result<(), End> {
        let queue = std::mem::take(&mut self.queue);
        if queue.len() >= FEWEST_FILES {
            match self.copy_group(&queue) {
                Err(Halt::Journal(e)) => return Err(End::Journal(e)),
                Err(Halt::Cancelled) => return Err(End::Cancelled),
                // The files are still pending, so the next step copies them.
                Ok(()) | Err(_) => {}
            }
        }
        for index in queue {
            if self.items[index].status == Status::Pending {
                self.finish_item(index)?;
            }
        }
        Ok(self.leave_complete_folders()?)
    }

    fn copy_group(&mut self, queue: &[usize]) -> Work<()> {
        let mut copies: Vec<SmallCopy> =
            queue.iter().filter_map(|index| self.prepare_small_copy(*index)).collect();
        if copies.len() < FEWEST_FILES {
            return Ok(());
        }
        self.store_temporary_steps(&mut copies)?;
        let mut left = Vec::new();
        let result = self.copy_and_place(copies, &mut left);
        let cleaned = self.clean_up_group(left);
        result.and(cleaned)
    }

    /// `None` if the name is in use, because then somebody has to decide.
    fn prepare_small_copy(&self, index: usize) -> Option<SmallCopy> {
        let target = self.planned_target(index).ok()?;
        if sys::is_case_change(&self.items[index].source, &target)
            || fsx::find_ident(&target) != Ok(None)
        {
            return None;
        }
        let temp = self.temporary_path(index, target.parent()?);
        Some(SmallCopy {
            index,
            temp,
            target,
            temp_step: 0,
            place_step: 0,
            is_made: false,
            counted: 0,
        })
    }

    fn store_temporary_steps(&mut self, copies: &mut [SmallCopy]) -> Work<()> {
        let steps = copies.iter().map(|copy| NewStep {
            item: copy.index,
            op: Op::Temp,
            a: &copy.temp,
            b: None,
            ident: None,
        });
        let mut ids = Vec::with_capacity(copies.len());
        self.journal.store_intended_steps(self.id, steps, |id| ids.push(id))?;
        for (copy, id) in copies.iter_mut().zip(ids) {
            copy.temp_step = id;
        }
        Ok(())
    }

    /// Files that did not get their name end in `left`.
    fn copy_and_place(&mut self, copies: Vec<SmallCopy>, left: &mut Vec<SmallCopy>) -> Work<()> {
        let mut written = Vec::with_capacity(copies.len());
        let mut copies = copies.into_iter();
        let result = copies.by_ref().try_for_each(|mut copy| {
            match self.write_small_file(&mut copy) {
                Ok(file) => written.push(Written { copy, file }),
                Err(halt) => {
                    left.push(copy);
                    // On a full disk the next files would fail too, and they would take the space
                    // that the finished ones need.
                    if !matches!(halt, Halt::Item(_) | Halt::Changed) {
                        return Err(halt);
                    }
                }
            }
            Ok(())
        });
        left.extend(copies);
        if let Err(halt @ (Halt::Cancelled | Halt::Journal(_))) = result {
            left.extend(written.into_iter().map(|written| written.copy));
            return Err(halt);
        }
        let flushed = self.flush_small_files(written, left)?;
        self.place_small_files(flushed, left)
    }

    fn write_small_file(&mut self, copy: &mut SmallCopy) -> Work<Handle> {
        self.shared.wait_while_paused()?;
        self.shared.update(|p| p.current.clone_from(&self.items[copy.index].source));
        self.probe.hit("temp.intended", &copy.temp)?;
        self.temp_made = false;
        self.counted = 0;
        let result = self.write_temporary_file(copy.index, &copy.temp);
        copy.is_made = self.temp_made;
        copy.counted = self.counted;
        let (_, file) = result?;
        // The disk can begin with this file while the next one is read.
        sys::copy::start_writing(&file);
        Ok(file)
    }

    fn flush_small_files(
        &mut self,
        written: Vec<Written>,
        left: &mut Vec<SmallCopy>,
    ) -> Work<Vec<(SmallCopy, Ident)>> {
        let mut flushed = Vec::with_capacity(written.len());
        let mut cancelled = Ok(());
        for Written { copy, file } in written {
            cancelled = cancelled.and_then(|()| self.shared.wait_while_paused());
            let result = match cancelled {
                Ok(()) => self.flush_small_file(&copy, &file),
                Err(_) => Err(Halt::Cancelled),
            };
            match result {
                Ok(ident) => flushed.push((copy, ident)),
                Err(_) => left.push(copy),
            }
        }
        if cancelled.is_err() {
            left.extend(flushed.into_iter().map(|(copy, _)| copy));
            return Err(Halt::Cancelled);
        }
        Ok(flushed)
    }

    fn flush_small_file(&self, copy: &SmallCopy, file: &Handle) -> Work<Ident> {
        sys::flush(file)?;
        self.probe.hit("temp.flushed", &copy.temp)?;
        self.read_ident_of_copy(copy.index, file)
    }

    /// Gives the files their names. They count as done only after their folders are flushed.
    fn place_small_files(
        &mut self,
        mut flushed: Vec<(SmallCopy, Ident)>,
        left: &mut Vec<SmallCopy>,
    ) -> Work<()> {
        let steps = flushed.iter().map(|(copy, ident)| NewStep {
            item: copy.index,
            op: Op::Place,
            a: &copy.temp,
            b: Some(&copy.target),
            ident: Some(ident),
        });
        let mut ids = Vec::with_capacity(flushed.len());
        let stored = self.journal.store_intended_steps(self.id, steps, |id| ids.push(id));
        if let Err(e) = stored {
            left.extend(flushed.into_iter().map(|(copy, _)| copy));
            return Err(e.into());
        }
        for ((copy, _), id) in flushed.iter_mut().zip(ids) {
            copy.place_step = id;
        }

        let mut placed = Vec::with_capacity(flushed.len());
        for (copy, _) in flushed {
            if self.place_small_file(&copy) {
                placed.push(copy);
            } else {
                self.journal.set_step_state(copy.place_step, StepState::Reversed);
                left.push(copy);
            }
        }
        let mut folders = BTreeMap::new();
        for copy in placed {
            let folder = copy.target.parent().map(Path::to_path_buf).unwrap_or_default();
            let flushed = *folders.entry(folder).or_insert_with_key(|folder| {
                sys::open_dir(folder).and_then(|d| sys::flush_dir(&d))
            });
            self.finish_small_copy(copy, flushed);
        }
        Ok(())
    }

    fn place_small_file(&mut self, copy: &SmallCopy) -> bool {
        let renamed = self.probe.hit("place.intended", &copy.target).and_then(|()| {
            fsx::rename_without_flushing(&self.probe, &copy.temp, &copy.target, false, false)
        });
        if matches!(renamed, Ok(Renamed::NoSafeWay) | Err(Errno::NOSYS)) {
            self.copies_alone = true;
        }
        matches!(renamed, Ok(Renamed::Done))
    }

    fn finish_small_copy(&mut self, copy: SmallCopy, flushed: Result<(), Errno>) {
        self.journal.set_step_state(copy.temp_step, StepState::Reversed);
        if let Err(errno) = flushed {
            self.journal.set_step_state(copy.place_step, StepState::Reversed);
            self.counted = copy.counted;
            self.mark_not_done(copy.index, errno.into());
            return;
        }
        self.journal.set_step_state(copy.place_step, StepState::Done);
        self.journal.set_final_path(copy.index, &copy.target);
        self.items[copy.index].placed = Some(copy.target);
        self.note_hard_link(copy.index);
        self.mark_done(copy.index);
        let _ = self.probe.hit("place.done", &copy.temp);
    }

    /// Removes the temporary files that got no name.
    fn clean_up_group(&mut self, left: Vec<SmallCopy>) -> Work<()> {
        if left.is_empty() {
            return Ok(());
        }
        // Recovery takes a missing temporary file for a finished rename, so the journal has to know
        // first that the rename did not happen.
        self.journal.write_waiting_facts(self.id)?;
        for copy in left {
            if copy.is_made {
                let _ = fsx::remove_temporary(&copy.temp);
            }
            self.journal.set_step_state(copy.temp_step, StepState::Reversed);
            self.shared.update(|p| p.bytes_done -= copy.counted.min(p.bytes_done));
        }
        Ok(())
    }
}
