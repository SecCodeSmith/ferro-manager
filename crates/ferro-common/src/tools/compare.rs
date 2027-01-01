//! Comparing the folders of both panels.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{Read, Result};
use std::time::{Duration, SystemTime};

use ferro_remote::Place;

use super::{Context, Form, Next, View, Watch, Work};
use crate::ask::Look;
use crate::format;
use crate::list::{Entry, read_folder};
use crate::pattern::Pattern;

/// File systems and servers store times differently.
const SAME_TIME: Duration = Duration::from_secs(2);
const BLOCK: u64 = 1 << 18;

pub fn start(context: &Context) -> Next {
    let (here, other) = (&context.here, &context.other);
    if here.place == other.place {
        return Next::Note("Both panels show the same folder.".into());
    }
    let places = [here, other].map(|view: &View| view.place.clone());
    let filters = [here, other].map(|view| Pattern::new(&view.filter));
    let hidden = context.options.hidden_files;
    let text = "Selects in both panels what is missing or differs on the other side.";
    let form = Form::new("Compare folders", text)
        .choice("Compare", &["Name, size and time", "Content"], 0)
        .button("Compare", Look::Main, move |answers| {
            let (places, filters) = (places.clone(), filters.clone());
            let with_content = answers.chosen(0) == 1;
            Next::Work(Work::new("Comparing the folders", move |watch| {
                let comparison = Comparison { places, filters, hidden, with_content };
                comparison.run(watch).unwrap_or_else(Next::Note)
            }))
        });
    Next::Ask(form)
}

struct Comparison {
    places: [Place; 2],
    filters: [Pattern; 2],
    hidden: bool,
    with_content: bool,
}

impl Comparison {
    /// Says why if the comparison is not possible.
    fn run(&self, watch: &Watch) -> std::result::Result<Next, String> {
        let (left, right) = (self.read(&self.places[0])?, self.read(&self.places[1])?);
        // The same name can have other large letters on Windows, but not on a server.
        let ignores_case = cfg!(windows) && self.places.iter().all(Place::is_local);
        let key = |entry: &Entry| match ignores_case {
            true => entry.name.to_ascii_lowercase(),
            false => entry.name.clone(),
        };
        let mut others: HashMap<OsString, &Entry> = right.iter().map(|e| (key(e), e)).collect();
        let mut marks = [HashSet::new(), HashSet::new()];
        let (mut unread, mut has_folders) = (0, false);
        for (done, entry) in left.iter().enumerate() {
            let Some(other) = others.remove(&key(entry)) else {
                marks[0].insert(entry.name.clone());
                continue;
            };
            has_folders |= entry.folder && other.folder;
            let differs = if entry.folder || other.folder {
                [entry.folder != other.folder; 2]
            } else if entry.link.is_some() || other.link.is_some() {
                [entry.link != other.link; 2]
            } else if !self.with_content {
                compare_times(entry, other)
            } else if entry.size != other.size {
                [true; 2]
            } else {
                watch.say(format!("{done} of {}: {}", format::items(left.len()), entry.shown));
                let is_same = self.have_same_content(entry, other, watch);
                if watch.is_stopped() {
                    return Ok(Next::Nothing);
                }
                if is_same.is_err() {
                    self.check_connections()?;
                    unread += 1;
                }
                [!is_same.unwrap_or(false); 2]
            };
            for ((differs, entry), marks) in differs.iter().zip([entry, other]).zip(&mut marks) {
                if *differs {
                    marks.insert(entry.name.clone());
                }
            }
        }
        marks[1].extend(others.into_values().map(|entry| entry.name.clone()));
        let note = self.describe(&marks, unread, has_folders);
        let [here, other] = marks;
        Ok(Next::Mark { here, other: Some(other), note })
    }

    /// What is in the folder now, because the shown rows can be old or not there yet. Files that
    /// one of the panels hides are left out on both sides.
    fn read(&self, place: &Place) -> std::result::Result<Vec<Entry>, String> {
        let content = read_folder(place, self.hidden);
        let content = content.map_err(|e| format!("{}: {e}", format::name(&place.path)))?;
        let mut entries = content.entries;
        entries.retain(|entry| self.filters.iter().all(|filter| entry.fits(filter)));
        Ok(entries)
    }

    /// After a lost connection every file would seem to differ.
    fn check_connections(&self) -> std::result::Result<(), String> {
        let mut servers = self.places.iter().filter_map(|place| place.server.as_ref());
        match servers.any(|server| server.is_lost()) {
            true => Err("The connection was lost, so nothing was compared.".into()),
            false => Ok(()),
        }
    }

    fn have_same_content(&self, a: &Entry, b: &Entry, watch: &Watch) -> Result<bool> {
        let mut files = [open(&self.places[0], a)?, open(&self.places[1], b)?];
        let mut blocks = [Vec::new(), Vec::new()];
        while !watch.is_stopped() {
            for (file, block) in files.iter_mut().zip(&mut blocks) {
                block.clear();
                file.take(BLOCK).read_to_end(block)?;
            }
            if blocks[0] != blocks[1] {
                return Ok(false);
            }
            if blocks[0].is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn describe(&self, marks: &[HashSet<OsString>; 2], unread: usize, has_folders: bool) -> String {
        let mut note = match marks.each_ref().map(HashSet::len) {
            [0, 0] if self.filters.iter().any(|filter| !filter.is_empty()) => {
                "The shown files are the same.".to_string()
            }
            [0, 0] => "The folders are the same.".to_string(),
            [here, other] => {
                format!("{} selected here, {other} in the other panel.", format::items(here))
            }
        };
        if unread > 0 {
            note.push_str(&format!(" {} could not be read.", format::items(unread)));
        }
        if has_folders {
            note.push_str(" The folders inside were not compared.");
        }
        note
    }
}

/// Opens a file, and never a pipe, because that could block for ever.
fn open(place: &Place, entry: &Entry) -> Result<Box<dyn Read>> {
    let path = place.path.join(&entry.name);
    Ok(match &place.server {
        Some(server) => Box::new(server.open_file(&path, 0).map_err(std::io::Error::other)?),
        None if fs::symlink_metadata(&path)?.is_file() => Box::new(File::open(path)?),
        None => return Err(std::io::ErrorKind::InvalidInput.into()),
    })
}

/// The newer file differs. With the same time and another size nobody knows which one is right.
fn compare_times(a: &Entry, b: &Entry) -> [bool; 2] {
    let is_newer = |a: Option<SystemTime>, b: Option<SystemTime>| {
        a.zip(b).is_some_and(|(a, b)| a.duration_since(b).is_ok_and(|by| by > SAME_TIME))
    };
    match [is_newer(a.modified, b.modified), is_newer(b.modified, a.modified)] {
        [false, false] => [a.size != b.size; 2],
        newer => newer,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::super::testing::{context, press};
    use super::super::{Answer, Answers};
    use super::*;

    const CONTENT: usize = 1;

    struct Test {
        context: Context,
        folders: [tempfile::TempDir; 2],
    }

    impl Test {
        fn new() -> Self {
            let folders = [(); 2].map(|()| tempfile::tempdir().unwrap());
            let mut context = context(&[], &[]);
            context.here.place = Place::local(folders[0].path());
            context.other.place = Place::local(folders[1].path());
            Self { context, folders }
        }

        /// Writes a file that was changed this many seconds after the others.
        fn write(&self, side: usize, name: &str, text: &str, seconds: u64) {
            let path = self.folders[side].path().join(name);
            fs::write(&path, text).unwrap();
            let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + seconds);
            File::options().write(true).open(path).unwrap().set_modified(time).unwrap();
        }

        fn work(&self, way: usize) -> Work {
            let next = press(start(&self.context), &Answers(vec![Answer::At(way)]));
            let Next::Work(work) = next else { panic!("no work") };
            work
        }

        /// The marked names of both sides, and the note.
        fn compare(&self, way: usize) -> ([String; 2], String) {
            let next = (self.work(way).run)(&Watch::default());
            let Next::Mark { here, other, note } = next else { panic!("no marks") };
            let list = |names: HashSet<OsString>| {
                let mut names: Vec<_> = names.iter().map(|name| name.to_str().unwrap()).collect();
                names.sort_unstable();
                names.join(" ")
            };
            ([list(here), list(other.unwrap())], note)
        }
    }

    fn expect(here: &str, other: &str) -> [String; 2] {
        [here.into(), other.into()]
    }

    /// Scenario: Compare by time
    #[test]
    fn times() {
        let test = Test::new();
        for (name, times) in [("same", [0, 0]), ("close", [2, 0]), ("new", [3, 0]), ("old", [0, 9])]
        {
            test.write(0, name, "text", times[0]);
            test.write(1, name, "text", times[1]);
        }
        test.write(0, "size", "text", 0);
        test.write(1, "size", "texts", 1);
        test.write(0, "left", "", 0);
        test.write(1, "right", "", 0);
        for (side, name) in [(0, "both"), (1, "both"), (1, "folder"), (0, "kind")] {
            fs::create_dir(test.folders[side].path().join(name)).unwrap();
        }
        test.write(1, "kind", "", 0);
        let (marks, note) = test.compare(0);
        assert_eq!(marks, expect("kind left new size", "folder kind old right size"));
        let text =
            "4 items selected here, 5 in the other panel. The folders inside were not compared.";
        assert_eq!(note, text);
    }

    /// Scenario: Compare the content
    #[test]
    fn content() {
        let test = Test::new();
        let long = "x".repeat(BLOCK as usize + 10);
        for (name, a, b) in [
            ("same", &*long, &*long),
            ("end", &long, &format!("{}y", &long[1..])),
            ("size", "a", ""),
        ] {
            test.write(0, name, a, 50);
            test.write(1, name, b, 0);
        }
        assert_eq!(test.compare(CONTENT).0, expect("end size", "end size"));
    }

    /// Scenario: The folders are the same
    /// Scenario: The same folder twice
    #[test]
    fn same() {
        let mut test = Test::new();
        for side in 0..2 {
            test.write(side, "a", "a", 0);
        }
        for way in [0, CONTENT] {
            assert_eq!(test.compare(way), (expect("", ""), "The folders are the same.".into()));
        }
        test.context.other.place = test.context.here.place.clone();
        let next = start(&test.context);
        assert!(matches!(next, Next::Note(text) if text == "Both panels show the same folder."));
    }

    /// Scenario: Compare filtered panels
    #[test]
    fn filtered() {
        let mut test = Test::new();
        test.write(1, "b.txt", "b", 0);
        test.context.here.filter = "*.jpg".into();
        let (marks, note) = test.compare(0);
        assert_eq!((marks, note.as_str()), (expect("", ""), "The shown files are the same."));
        test.write(1, "a.jpg", "b", 0);
        assert_eq!(test.compare(0).0, expect("", "a.jpg"));
    }

    /// Scenario: Cancel a comparison
    #[test]
    fn cancel() {
        let test = Test::new();
        for side in 0..2 {
            test.write(side, "a", "a", 0);
        }
        let watch = Watch::default();
        watch.stop();
        assert!(matches!((test.work(CONTENT).run)(&watch), Next::Nothing));
    }

    #[test]
    fn missing_folder() {
        let mut test = Test::new();
        test.context.other.place = Place::local(test.folders[1].path().join("gone"));
        let next = (test.work(0).run)(&Watch::default());
        assert!(matches!(next, Next::Note(text) if text == "gone: This folder does not exist."));
    }

    /// Scenario: A file cannot be compared
    #[cfg(unix)]
    #[test]
    fn special_files() {
        let test = Test::new();
        for (side, folder) in test.folders.iter().enumerate() {
            let mut pipe = std::process::Command::new("mkfifo");
            assert!(pipe.arg(folder.path().join("pipe")).status().unwrap().success());
            let link = |to, name| std::os::unix::fs::symlink(to, folder.path().join(name)).unwrap();
            link("nowhere", "same");
            link(["a", "b"][side], "other");
        }
        test.write(1, "a", "", 0);
        let (marks, note) = test.compare(CONTENT);
        assert_eq!(marks, expect("other pipe", "a other pipe"));
        assert!(note.ends_with("1 item could not be read."), "{note}");
    }
}
