//! Building the plan that reverses a finished job.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::fsx::{self, Ident};
use crate::journal::{Op, Step, StepState};
use crate::plan::{Action, Item, JobKind, Plan};
use crate::sys;

struct Undo<'a> {
    old: &'a [Item],
    steps: HashMap<usize, Vec<&'a Step>>,
    items: Vec<Item>,
}

impl<'a> Undo<'a> {
    fn find_step(&self, item: usize, op: Op) -> Option<&'a Step> {
        self.steps.get(&item)?.iter().rev().find(|step| step.op == op).copied()
    }

    fn add_item(&mut self, item: Item, parent: Option<usize>) -> usize {
        let index = self.items.len();
        self.items.push(Item { parent, end: index + 1, ..item });
        index
    }

    /// Whether a created folder contains only what the job put there, without any later change.
    fn is_untouched(&self, item: usize) -> bool {
        let mut expected: HashMap<&Path, &Ident> = HashMap::new();
        for index in item..self.old[item].end {
            if self.find_step(index, Op::Trash).is_some() {
                return false;
            }
            let created = self.find_step(index, Op::Folder);
            let placed = self.find_step(index, Op::Place);
            let found = created
                .map(|step| (Some(&step.a), &step.ident))
                .or_else(|| placed.map(|step| (step.b.as_ref(), &step.ident)));
            if let Some((Some(path), Some(ident))) = found {
                expected.insert(path, ident);
            }
        }
        let Some(root) = self.find_step(item, Op::Folder) else { return false };
        let mut open = vec![root.a.clone()];
        while let Some(path) = open.pop() {
            let Ok(now) = fsx::read_ident_of_path(&path) else { return false };
            if !expected.get(path.as_path()).is_some_and(|ident| ident.unchanged(&now)) {
                return false;
            }
            if now.is_dir() {
                let Ok(names) = sys::list_names(&path) else { return false };
                open.extend(names.into_iter().map(|name| path.join(name)));
            }
        }
        true
    }

    /// Puts an item that was overwritten back, after the new one left its place.
    fn add_restore_of_overwritten(&mut self, item: usize, parent: Option<usize>) {
        if let Some(step) = self.find_step(item, Op::Trash)
            && let (Some(stored), Some(ident)) = (&step.b, step.ident)
        {
            let restore = Item::new(Action::Restore, stored.clone(), Some(step.a.clone()), ident);
            self.add_item(Item { undoes: Some(step.id), ..restore }, parent);
        }
    }

    fn add_reversed_item(&mut self, index: usize, parent: Option<usize>) {
        let old = &self.old[index];
        let source = old.source.clone();
        if old.action == Action::Folder {
            self.add_reversed_folder(index, parent);
        } else if old.action == Action::NewFolder {
            self.add_removal_of_new_folder(index);
            return;
        } else if old.action == Action::Trash {
            self.add_restore_of_overwritten(index, parent);
            return;
        } else if let Some(step) = self.find_step(index, Op::Place) {
            let (Some(place), Some(ident)) = (step.b.clone(), step.ident) else { return };
            let moved = self.find_step(index, Op::Remove).is_some();
            let back = if moved {
                let copy = Item::new(Action::Copy, place, Some(source), ident);
                Item { remove_source: true, ..copy }
            } else {
                Item::new(Action::Trash, place, None, ident)
            };
            self.add_item(Item { undoes: Some(step.id), ..back }, parent);
        } else if let Some(step) = self.find_step(index, Op::Rename) {
            let (Some(place), Some(ident)) = (step.b.clone(), step.ident) else { return };
            let back = Item::new(Action::Rename, place, Some(source), ident);
            self.add_item(Item { undoes: Some(step.id), ..back }, parent);
        }
        if old.action != Action::Folder {
            self.add_restore_of_overwritten(index, None);
        }
    }

    /// Removes the folder only if it is still the same one and empty.
    fn add_removal_of_new_folder(&mut self, index: usize) {
        if let Some(step) = self.find_step(index, Op::Folder)
            && let Some(ident) = step.ident
        {
            let tidy = Item::new(Action::Tidy, step.a.clone(), None, ident);
            self.add_item(Item { undoes: Some(step.id), ..tidy }, None);
        }
    }

    fn add_reversed_folder(&mut self, index: usize, parent: Option<usize>) {
        let old = &self.old[index];
        let created = self.find_step(index, Op::Folder);
        let place: Option<PathBuf> = old.placed.clone().or(created.map(|step| step.a.clone()));
        let Some(place) = place else { return };
        let undoes = created.map(|step| step.id);
        let Ok(mut now) = fsx::read_ident_of_path(&place) else {
            if let Some(ident) = created.and_then(|step| step.ident) {
                // The folder is gone. The item is kept so that the report says so.
                let gone = Item::new(Action::Tidy, place, None, ident);
                self.add_item(Item { undoes, ..gone }, parent);
            }
            return;
        };

        let new = if old.remove_source {
            (now.mode, now.mtime_s, now.mtime_ns) =
                (old.ident.mode, old.ident.mtime_s, old.ident.mtime_ns);
            let back = Item::new(Action::Folder, place, Some(old.source.clone()), now);
            Some(self.add_item(Item { undoes, remove_source: created.is_some(), ..back }, parent))
        } else if created.is_some() {
            if self.is_untouched(index) {
                let whole = Item::new(Action::Trash, place, None, now);
                self.add_item(Item { undoes, ..whole }, parent);
                return;
            }
            Some(
                self.add_item(Item { undoes, ..Item::new(Action::Tidy, place, None, now) }, parent),
            )
        } else {
            None
        };

        let mut child = index + 1;
        while child < old.end {
            self.add_reversed_item(child, new);
            child = self.old[child].end;
        }
        if let Some(new) = new {
            self.items[new].end = self.items.len();
        }
        self.add_restore_of_overwritten(index, None);
    }
}

/// The items that reverse the finished steps of a job, last item first.
pub(crate) fn plan_undo(job: i64, old: &[Item], steps: &[Step]) -> Plan {
    let mut by_item: HashMap<usize, Vec<&Step>> = HashMap::new();
    for step in steps.iter().filter(|step| step.state == StepState::Done) {
        by_item.entry(step.item).or_default().push(step);
    }
    let mut undo = Undo { old, steps: by_item, items: Vec::new() };
    let tops: Vec<usize> = (0..old.len()).filter(|i| old[*i].parent.is_none()).collect();
    for top in tops.into_iter().rev() {
        undo.add_reversed_item(top, None);
    }
    Plan {
        kind: JobKind::Undo,
        target: None,
        total_bytes: undo.items.iter().map(Item::bytes).sum(),
        items: undo.items,
        undoes: Some(job),
        conflicts: Vec::new(),
        problems: Vec::new(),
        free_bytes: None,
    }
}
