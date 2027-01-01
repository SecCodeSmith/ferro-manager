//! Runs functions in tests like the apps do.
#![allow(clippy::unwrap_used)]

/// A real OpenSSH server.
#[cfg(unix)]
#[path = "../../../ferro-remote/tests/common/mod.rs"]
pub mod server;

use std::path::PathBuf;

use ferro_remote::Place;

use super::{Answer, Answers, Context, Field, Next, View, Watch};
use crate::list::{Entry, read_folder};

/// The folders `from` with `a.txt`, `b.txt` and `folder`, and an empty `to`.
pub struct Files(tempfile::TempDir);

impl Files {
    pub fn new() -> Self {
        let files = Self(tempfile::tempdir().unwrap());
        std::fs::create_dir_all(files.path("from/folder")).unwrap();
        std::fs::create_dir(files.path("to")).unwrap();
        files.write("from/a.txt", "a");
        files.write("from/b.txt", "b");
        files
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.path().canonicalize().unwrap().join(name)
    }

    pub fn write(&self, name: &str, text: &str) {
        std::fs::write(self.path(name), text).unwrap();
    }

    pub fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap()
    }

    /// Two panels, and the selected names in the first one.
    pub fn context(&self, here: &str, other: &str, selected: &[&str]) -> Context {
        let view = |folder: &str, selected: &[&str]| {
            let place = Place::local(self.path(folder));
            let entries = read_folder(&place, false).unwrap().entries;
            let marked = !selected.is_empty();
            let selected = selected.iter().map(|name| place.path.join(name)).collect();
            View { place, entries, selected, marked, filter: String::new() }
        };
        let (here, other) = (view(here, selected), view(other, &[]));
        Context { here, other, options: Default::default(), state: self.path("state") }
    }
}

/// A panel with these names. The ones of folders end with `/`.
pub fn context(names: &[&str], marks: &[&str]) -> Context {
    let entry = |name: &&str| Entry {
        name: name.trim_end_matches('/').into(),
        shown: name.trim_end_matches('/').into(),
        folder: name.ends_with('/'),
        link: None,
        size: 0,
        modified: None,
        counted: false,
    };
    let view = |folder: &str| View {
        place: Place::local(folder),
        entries: names.iter().map(entry).collect(),
        selected: marks.iter().map(|name| PathBuf::from(folder).join(name)).collect(),
        marked: !marks.is_empty(),
        filter: String::new(),
    };
    let (here, other) = (view("here"), view("other"));
    Context { here, other, options: Default::default(), state: PathBuf::new() }
}

/// Runs work until there is something else to do.
pub fn follow(next: Next) -> Next {
    match next {
        Next::Work(work) => follow((work.run)(&Watch::default())),
        next => next,
    }
}

/// Presses the main button of a form with these answers.
pub fn press(next: Next, answers: &Answers) -> Next {
    let Next::Ask(form) = follow(next) else { panic!("a form was expected") };
    (form.buttons.last().unwrap().call)(answers)
}

/// The title of a form, and its answers if the person changes nothing.
pub fn read_form(next: Next) -> (String, Answers) {
    let Next::Ask(form) = follow(next) else { panic!("a form was expected") };
    let read = |field: &Field| match field {
        Field::Text { value, .. } => Answer::Text(value.clone()),
        Field::Check { on, .. } => Answer::On(*on),
        Field::Choice { at, .. } => Answer::At(*at),
        _ => Answer::Nothing,
    };
    (form.title, Answers(form.fields.iter().map(read).collect()))
}
