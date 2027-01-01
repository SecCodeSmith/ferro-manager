//! Folders that the person wants to find again.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ferro_remote::Place;

use super::complete::wait_shortly;
use super::{Context, Form, Next, archive};
use crate::ask::{self, Look};
use crate::format;

/// The settings have a path for each name, and then the name of the connection if there is one.
/// This is the type of the changed keys too, so that reading and writing it adds no code.
pub type Favourites = BTreeMap<String, Vec<String>>;

/// The usable ones. The others were written by hand, and stay in the file.
pub fn list(all: &Favourites) -> Vec<Favourite> {
    let read = |(name, parts): (&String, &Vec<String>)| {
        let (path, server) = match parts.as_slice() {
            [path] => (path, None),
            [path, server] => (path, Some(server.clone())),
            _ => return None,
        };
        Some(Favourite { name: name.clone(), server, path: path.into() })
    };
    all.iter().filter_map(read).collect()
}

/// A folder with a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Favourite {
    pub name: String,
    /// The name of the connection, or nothing for this computer.
    pub server: Option<String>,
    pub path: PathBuf,
}

impl Favourite {
    fn new(name: &str, place: &Place) -> Self {
        let server = place.server.as_ref().map(|server| server.profile().name.clone());
        Self { name: name.into(), server, path: ask::path_text(place).into() }
    }

    /// Where it is, for the lists.
    pub fn describe(&self) -> String {
        match &self.server {
            Some(server) => format!("{server}: {}", format::server_path(&self.path)),
            None => format::folder(&self.path),
        }
    }

    /// Opens the folder, or says [`Next::Again`] if it is gone.
    pub fn open(&self) -> Next {
        let path = self.path.clone();
        if let Some(server) = self.server.clone() {
            return Next::OpenSaved { server, path };
        }
        // Without an answer in time the panel waits for the folder and says so.
        let is_gone = Arc::new(AtomicBool::new(false));
        let answer = Arc::clone(&is_gone);
        wait_shortly(Box::new(move |_| answer.store(!path.is_dir(), Ordering::Relaxed)));
        if is_gone.load(Ordering::Relaxed) {
            return Next::Again(format!("There is no folder {} any more.", self.describe()));
        }
        Next::Open(Place::local(self.path.clone()))
    }
}

pub fn start(context: &Context) -> Next {
    let (all, place) = (list(&context.options.favourites), context.here.place.clone());
    let known = context.options.favourites.clone();
    let text = if all.is_empty() { "Keep the folders here that you use often." } else { "" };
    let mut form = Form::new("Favourites", text).close("Close");
    let add = move |_: &_| ask_name(&place, &known);
    if all.is_empty() {
        return Next::Ask(form.button("Add this folder", Look::Main, add));
    }
    form = form.list(all.iter().map(|one| (one.name.clone(), one.describe())).collect());
    let rows = all.clone();
    form = form.button("Remove", Look::Plain, move |answers| match rows.get(answers.chosen(0)) {
        Some(one) => remove(one.name.clone()),
        None => Next::Nothing,
    });
    form = form.button("Add this folder", Look::Plain, add);
    Next::Ask(form.button("Open", Look::Main, move |answers| {
        all.get(answers.chosen(0)).map_or(Next::Nothing, Favourite::open)
    }))
}

fn remove(name: String) -> Next {
    let note = format!("{name} is no favourite any more. The folder itself stays.");
    Next::Change(Box::new(move |options| drop(options.favourites.remove(&name))), note)
}

/// The form for a new favourite, unless the folder cannot be one.
fn ask_name(place: &Place, all: &Favourites) -> Next {
    if archive::is_inside(place) {
        return Next::Again("A folder in an archive cannot be a favourite.".into());
    }
    // The settings are text, and could not be saved at all with such a path.
    if place.path.to_str().is_none() {
        return Next::Again("This folder has unknown characters in its path.".into());
    }
    let new = Favourite::new(&ask::target_name(place), place);
    if let Some(one) = list(all).iter().find(|one| one.server == new.server && one.path == new.path)
    {
        return Next::Again(format!("This folder is a favourite already: {}.", one.name));
    }
    let all = all.clone();
    let parts: Vec<String> =
        [Some(ask::path_text(place)), new.server.clone()].into_iter().flatten().collect();
    let form = Form::new("Add a favourite", &new.describe()).text("Name", &new.name, "");
    Next::Ask(form.button("Add", Look::Main, move |answers| {
        let name = answers.text(0).trim();
        if name.is_empty() {
            return Next::Again("Give the favourite a name.".into());
        }
        if all.contains_key(name) {
            return Next::Again(format!("Another favourite has the name {name}."));
        }
        let (name, parts) = (name.to_string(), parts.clone());
        let note = format!("{name} is a favourite now.");
        Next::Change(Box::new(|options| drop(options.favourites.insert(name, parts))), note)
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::options::Options;
    use crate::tools::{Answer, Answers, View};

    fn context(path: PathBuf, favourites: Favourites) -> Context {
        let (entries, selected) = (Vec::new(), Vec::new());
        let here = View {
            place: Place::local(path),
            entries,
            selected,
            marked: false,
            filter: String::new(),
        };
        let mut options = Options::default();
        options.favourites = favourites;
        Context { other: here.clone(), here, options, state: PathBuf::new() }
    }

    fn press(next: Next, button: &str, answer: Answer) -> Next {
        let Next::Ask(form) = next else { panic!("no form") };
        let button = form.buttons.iter().find(|one| one.name == button).unwrap();
        (button.call)(&Answers(vec![answer]))
    }

    /// Scenario: A favourite that cannot be added
    #[test]
    fn refused() {
        let folder = std::env::temp_dir();
        let add = |context: &Context| press(start(context), "Add this folder", Answer::At(0));
        let context = context(folder, [("Work".into(), vec!["nowhere".into()])].into());
        for (name, reason) in [(" ", "Give the"), ("Work", "Another favourite")] {
            let next = press(add(&context), "Add", Answer::Text(name.into()));
            assert!(matches!(next, Next::Again(text) if text.starts_with(reason)));
        }
        let next = press(add(&context), "Add", Answer::Text(" New ".into()));
        let Next::Change(change, _) = next else { panic!("not added") };
        let mut after = context.clone();
        change(&mut after.options);
        assert!(after.options.favourites.contains_key("New"));
        assert!(matches!(add(&after), Next::Again(text) if text.contains("already: New")));
    }

    /// Scenario: A favourite written by hand
    #[test]
    fn by_hand() {
        let parts = |parts: &[&str]| parts.iter().map(ToString::to_string).collect::<Vec<_>>();
        let all = [
            ("bad".into(), parts(&[])),
            ("here".into(), parts(&["/srv"])),
            ("there".into(), parts(&["/srv", "Web server"])),
        ];
        let found = list(&all.into());
        assert_eq!(found.len(), 2);
        assert!(found[0].server.is_none());
        assert_eq!(found[1].describe(), "Web server: /srv");
    }

    #[cfg(unix)]
    #[test]
    fn unknown_characters() {
        use std::os::unix::ffi::OsStringExt;
        let path = std::ffi::OsString::from_vec(b"/tmp/\xff".to_vec()).into();
        let next =
            press(start(&context(path, Favourites::new())), "Add this folder", Answer::Nothing);
        assert!(matches!(next, Next::Again(text) if text.contains("unknown characters")));
    }
}
