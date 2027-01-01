//! Functions that work the same in both apps. They ask with a [`Form`] and answer with a
//! [`Next`], and each app only shows that in its own way.

pub mod access;
pub mod archive;
pub mod compare;
pub mod complete;
pub mod favourites;
pub mod find;
pub mod folder_size;
pub mod jump;
pub mod link;
pub mod rename;
pub mod select;

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use ferro_core::Request;
use ferro_remote::Place;

use crate::ask::Look;
use crate::list::Entry;
use crate::options::Options;

/// A panel as it was when the function started.
#[derive(Clone)]
pub struct View {
    pub place: Place,
    /// The shown items, without the row for the folder above.
    pub entries: Vec<Entry>,
    /// The marked items, or the one with the cursor.
    pub selected: Vec<PathBuf>,
    /// The person marked them. Otherwise only the cursor is there.
    pub marked: bool,
    /// The pattern that hides other files. Empty without one.
    pub filter: String,
}

/// What a function can know.
#[derive(Clone)]
pub struct Context {
    /// The active panel.
    pub here: View,
    pub other: View,
    pub options: Options,
    /// A private folder for the files of Ferro itself.
    pub state: PathBuf,
}

/// What the app does next.
pub enum Next {
    Nothing,
    /// Says something below the panels.
    Note(String),
    Ask(Form),
    /// Shows the same form again, with the reason. Only for a button of a form.
    Again(String),
    Work(Work),
    /// Opens a folder in the active panel.
    Open(Place),
    /// Opens the folder of an item in the active panel, with the cursor on the item.
    ShowItem(Place),
    /// Opens a folder on a saved server that is not connected yet.
    OpenSaved {
        server: String,
        path: PathBuf,
    },
    /// Marks exactly these names, and with `other` also in the other panel.
    Mark {
        here: HashSet<OsString>,
        other: Option<HashSet<OsString>>,
        note: String,
    },
    /// Shows only the files of the active panel that fit the pattern. Empty shows all.
    Filter(String),
    /// The sizes of folders in the active panel, if it still shows this place.
    Sizes {
        place: Place,
        sizes: Vec<(OsString, u64)>,
        note: String,
    },
    /// A job on this computer that can be undone. The items are for the words.
    Run(Request, Vec<PathBuf>),
    /// Files were changed: both panels read again.
    Done(String),
    /// Changes the settings and saves them.
    Change(Box<dyn FnOnce(&mut Options) + Send>, String),
}

/// Slow work on another thread, behind a window that can stop it.
pub struct Work {
    pub title: String,
    /// The word on the button.
    pub stop: &'static str,
    /// What was found before the stop is used. Otherwise nothing happens after it.
    pub keeps_partial: bool,
    pub run: Box<dyn FnOnce(&Watch) -> Next + Send>,
}

impl Work {
    pub fn new(title: &str, run: impl FnOnce(&Watch) -> Next + Send + 'static) -> Self {
        Self { title: title.into(), stop: "Cancel", keeps_partial: false, run: Box::new(run) }
    }

    /// Work that is useful even if it is stopped early.
    pub fn until_stopped(self) -> Self {
        Self { stop: "Stop", keeps_partial: true, ..self }
    }
}

/// The connection between work and the window that shows it.
#[derive(Default)]
pub struct Watch {
    stopped: AtomicBool,
    text: Mutex<String>,
}

impl Watch {
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }

    /// Work asks this often, and ends soon after a stop.
    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    /// Tells how far the work is.
    pub fn say(&self, text: String) {
        *self.text.lock().unwrap_or_else(PoisonError::into_inner) = text;
    }

    pub fn text(&self) -> String {
        self.text.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

#[derive(Clone)]
pub enum Field {
    Text {
        name: String,
        value: String,
        hint: String,
    },
    Check {
        name: String,
        on: bool,
    },
    /// One of several values.
    Choice {
        name: String,
        values: Vec<String>,
        at: usize,
    },
    /// Rows with a name and a remark. One is chosen.
    List {
        rows: Vec<(String, String)>,
    },
    /// Rows only for reading.
    Facts {
        rows: Vec<(String, String)>,
    },
}

/// What the person chose, one for each field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Text(String),
    On(bool),
    At(usize),
    Nothing,
}

#[derive(Debug, Clone, Default)]
pub struct Answers(pub Vec<Answer>);

impl Answers {
    pub fn text(&self, index: usize) -> &str {
        match self.0.get(index) {
            Some(Answer::Text(text)) => text,
            _ => "",
        }
    }

    pub fn is_on(&self, index: usize) -> bool {
        matches!(self.0.get(index), Some(Answer::On(true)))
    }

    pub fn chosen(&self, index: usize) -> usize {
        match self.0.get(index) {
            Some(Answer::At(at)) => *at,
            _ => 0,
        }
    }
}

type Call = Arc<dyn Fn(&Answers) -> Next + Send + Sync>;

#[derive(Clone)]
pub struct Button {
    pub name: String,
    pub look: Look,
    pub call: Call,
}

/// A window with fields. Before the buttons there is always one that only closes it.
#[derive(Clone)]
pub struct Form {
    pub title: String,
    pub text: String,
    pub close: &'static str,
    pub fields: Vec<Field>,
    pub buttons: Vec<Button>,
}

impl Form {
    pub fn new(title: &str, text: &str) -> Self {
        let (title, text) = (title.into(), text.into());
        Self { title, text, close: "Cancel", fields: Vec::new(), buttons: Vec::new() }
    }

    /// Another word for the button that only closes the window.
    pub fn close(self, close: &'static str) -> Self {
        Self { close, ..self }
    }

    pub fn field(mut self, field: Field) -> Self {
        self.fields.push(field);
        self
    }

    pub fn text(self, name: &str, value: &str, hint: &str) -> Self {
        self.field(Field::Text { name: name.into(), value: value.into(), hint: hint.into() })
    }

    pub fn check(self, name: &str, on: bool) -> Self {
        self.field(Field::Check { name: name.into(), on })
    }

    pub fn choice(self, name: &str, values: &[&str], at: usize) -> Self {
        let values = values.iter().map(ToString::to_string).collect();
        self.field(Field::Choice { name: name.into(), values, at })
    }

    pub fn list(self, rows: Vec<(String, String)>) -> Self {
        self.field(Field::List { rows })
    }

    pub fn facts(self, rows: Vec<(String, String)>) -> Self {
        self.field(Field::Facts { rows })
    }

    /// Enter presses the one with [`Look::Main`].
    pub fn button(
        mut self,
        name: &str,
        look: Look,
        call: impl Fn(&Answers) -> Next + Send + Sync + 'static,
    ) -> Self {
        self.buttons.push(Button { name: name.into(), look, call: Arc::new(call) });
        self
    }
}

/// Starts the function of a command, or returns nothing if the command is not one of these.
pub fn start(command: &str, context: &Context) -> Option<Next> {
    Some(match command {
        "find" => find::start(context),
        "folder-size" => folder_size::start(context),
        "permissions" => access::start(context),
        "new-link" => link::start(context),
        "compare" => compare::start(context),
        "mark-pattern" => select::start_marking(context, true),
        "unmark-pattern" => select::start_marking(context, false),
        "invert" => select::invert(context),
        "filter" => select::start_filter(context),
        "favourites" => favourites::start(context),
        // Only for several items. One item has its own form.
        "rename-many" => rename::start(context),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A panel with these names. The ones of folders end with `/`.
    pub(super) fn context(names: &[&str], marks: &[&str]) -> Context {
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
        Context { here, other, options: Options::default(), state: PathBuf::new() }
    }

    /// Presses the last button of a form.
    pub(super) fn press(next: Next, answers: &Answers) -> Next {
        let Next::Ask(form) = next else { panic!("no form") };
        (form.buttons[form.buttons.len() - 1].call)(answers)
    }
}
