//! Creating links.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use ferro_core::{Reason, check_name};
use ferro_remote::Place;

use super::{Answers, Context, Form, Next, Work};
use crate::ask::{self, Look};
use crate::{format, sys, text};

const TEXT: &str = "A symbolic link leads to the path of the item. A hard link is one more name \
                    of the same file.";
const TEXT_SYMBOLIC: &str = "The link leads to the path of the item.";
const IN_USE: &str = "This name is already in use there.";

// The fields of the form.
const NAME: usize = 0;
const RELATIVE: usize = 1;
/// Only for files on this computer.
const KIND: usize = 2;

/// What the link leads to, and where it will be.
struct Plan {
    target: PathBuf,
    is_folder: bool,
    can_be_hard: bool,
    folder: Place,
    /// The shown names in the folder.
    used: HashSet<OsString>,
    name: OsString,
}

pub fn start(context: &Context) -> Next {
    let (here, folder) = (&context.here, context.other.place.clone());
    let target = match text::choose_one(here.selected.clone()) {
        Ok(target) => target,
        Err(reason) => return Next::Note(reason),
    };
    if !here.place.is_on_same_machine(&folder) {
        return Next::Note(
            "A link works only on one computer. Open folders of the same one in both panels."
                .into(),
        );
    }
    let Some(own_name) = target.file_name() else { return Next::Nothing };
    let entry = here.entries.iter().find(|entry| entry.name == own_name);
    let is_folder = entry.is_some_and(|entry| entry.folder);
    let is_link = entry.is_some_and(|entry| entry.link.is_some());
    let mut used: HashSet<_> = context.other.entries.iter().map(|e| e.name.clone()).collect();
    if here.place == folder {
        used.insert(own_name.to_os_string());
    }
    let name = find_free_name(own_name, &used);
    let can_be_hard = folder.is_local() && (!is_folder || is_link);
    let plan = Plan { target, is_folder, can_be_hard, folder, used, name };
    let first = Answers(vec![super::Answer::Text(plan.name.to_string_lossy().into_owned())]);
    let text = if can_be_hard { TEXT } else { TEXT_SYMBOLIC };
    Next::Ask(build_form(&Arc::new(plan), &first, text))
}

/// The name itself, or for example `a.txt link 2`.
fn find_free_name(name: &OsStr, used: &HashSet<OsString>) -> OsString {
    let mut free = name.to_os_string();
    let mut number = 1;
    while used.contains(&free) {
        free = name.to_os_string();
        free.push(" link");
        if number > 1 {
            free.push(format!(" {number}"));
        }
        number += 1;
    }
    free
}

/// The form with what the person chose before, if it comes back.
fn build_form(plan: &Arc<Plan>, before: &Answers, text: &str) -> Form {
    let title = format!(
        "Create a link to {} in {}",
        format::name(&plan.target),
        ask::place_path(&plan.folder)
    );
    let mut form = Form::new(&title, text)
        .text("Name", before.text(NAME), "")
        .check("Relative path", before.is_on(RELATIVE));
    if plan.can_be_hard {
        form = form.choice("Kind", &["Symbolic link", "Hard link"], before.chosen(KIND));
    }
    let plan = Arc::clone(plan);
    form.button("Create", Look::Main, move |answers| {
        let name = plan.read_name(answers.text(NAME));
        if let Err(e) = check_name(&name) {
            return Next::Again(format::sentence(&e.to_string()));
        }
        if plan.used.contains(&name) {
            return Next::Again(IN_USE.into());
        }
        let (plan, answers) = (Arc::clone(&plan), answers.clone());
        Next::Work(Work::new("Creating the link", move |_| match plan.create(&name, &answers) {
            Ok(()) => Next::Done(format!("Created the link {}.", name.to_string_lossy())),
            Err(reason) => Next::Ask(build_form(&plan, &answers, &reason)),
        }))
    })
}

impl Plan {
    /// A name that is not text cannot be shown, but it can stay as it is.
    fn read_name(&self, text: &str) -> OsString {
        if text == self.name.to_string_lossy() { self.name.clone() } else { text.into() }
    }

    fn create(&self, name: &OsStr, answers: &Answers) -> Result<(), String> {
        let is_hard = answers.chosen(KIND) == 1;
        let target = match answers.is_on(RELATIVE) && !is_hard {
            true => self.find_relative_target()?,
            false => self.target.clone(),
        };
        let result = match &self.folder.server {
            Some(server) => server.create_link(&self.folder.path, name, &target),
            None => {
                let link = self.folder.path.join(name);
                let result = match is_hard {
                    true => std::fs::hard_link(&target, link),
                    false => sys::create_link(&target, &link, self.is_folder),
                };
                result.map_err(read_reason)
            }
        };
        result.map_err(explain)
    }

    /// The system starts in the real folder of the link, so links on the way are not used.
    fn find_relative_target(&self) -> Result<PathBuf, String> {
        let find_real = |folder: &Path| match &self.folder.server {
            Some(server) => server.find_real_folder(folder),
            None => std::fs::canonicalize(folder).map_err(read_reason),
        };
        let (Some(folder), Some(name)) = (self.target.parent(), self.target.file_name()) else {
            return Ok(self.target.clone());
        };
        let (from, to) = (find_real(&self.folder.path), find_real(folder));
        find_way(&from.map_err(explain)?, &to.map_err(explain)?.join(name))
            .ok_or_else(|| "There is no relative path to another disk.".into())
    }
}

fn explain(reason: Reason) -> String {
    match reason {
        Reason::Exists => IN_USE.into(),
        Reason::Permission => "You have no permission to create this link here.".into(),
        Reason::OtherDisk => "A hard link works only on the same disk.".into(),
        Reason::NotFound => "The item or the folder is not there any more.".into(),
        reason => format::sentence(&reason.to_string()),
    }
}

#[allow(clippy::needless_pass_by_value)] // for `map_err`
fn read_reason(error: std::io::Error) -> Reason {
    match error.kind() {
        ErrorKind::AlreadyExists => Reason::Exists,
        ErrorKind::PermissionDenied => Reason::Permission,
        ErrorKind::CrossesDevices => Reason::OtherDisk,
        ErrorKind::NotFound => Reason::NotFound,
        _ => Reason::System(error.to_string()),
    }
}

/// The way from a folder to an item, such as `../photos/a.jpg`. Drives of Windows have none.
fn find_way(from: &Path, to: &Path) -> Option<PathBuf> {
    let (from, to): (Vec<_>, Vec<_>) = (from.components().collect(), to.components().collect());
    let same = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut way: PathBuf = from[same..].iter().map(|_| Component::ParentDir).collect();
    way.extend(&to[same..]);
    (same > 0).then_some(way)
}

#[cfg(test)]
mod tests;
