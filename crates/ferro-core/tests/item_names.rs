//! Scenarios of the `item-names` specification. Each test names its scenario.
#![allow(missing_docs)]
mod common;

use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;

use common::*;
use ferro_core::{Answer, Error, JobKind, Options, Reason, Request, Status};

fn rename(w: &World, from: &str, name: &str) -> Request {
    Request::Rename { source: w.from.join(from), name: name.into() }
}

fn new_folder(w: &World, name: &str) -> Request {
    Request::NewFolder { parent: w.from.clone(), name: name.into() }
}

/// Scenario: Another name
/// Scenario: Undo a rename
#[test]
fn another_name() {
    let w = World::new();
    build_tree(&w.from.join("tree"), 3);
    write(w.from.join("a"), "x");
    let _ = link_file("no such file", w.from.join("link"));
    for (old, new) in [("a", "b c.txt"), ("tree", "-other"), ("link", ".hidden")] {
        if gone(w.from.join(old)) {
            continue; // exFAT has no links
        }
        let before = (snapshot(&w.from), fs::symlink_metadata(w.from.join(old)).expect("old"));
        let report = w.run(rename(&w, old, new));
        assert_eq!((report.done(), report.items.len()), (1, 1), "{report:#?}");
        let now = fs::symlink_metadata(w.from.join(new)).expect("new");
        assert_eq!((now.len(), details(&now), now.modified().expect("time")), {
            let old = &before.1;
            (old.len(), details(old), old.modified().expect("time"))
        });
        assert!(gone(w.from.join(old)));
        let history = w.engine().history(1).expect("history").remove(0);
        assert_eq!((history.kind, history.target), (JobKind::Rename, Some(w.from.join(new))));
        assert!(history.can_undo);
        assert_eq!(w.undo_last().done(), 1);
        assert_eq!(snapshot(&w.from), before.0);
    }
    assert_eq!(w.trashed().len(), 0);
}

/// Scenario: Undo a rename
#[test]
fn old_name_is_in_use_again() {
    let w = World::new();
    write(w.from.join("a"), "mine");
    w.run(rename(&w, "a", "b"));
    write(w.from.join("a"), "other");
    let report = w.undo_last();
    assert_eq!((report.items[0].status, report.failed()), (Status::Skipped, 0));
    assert_eq!((read(w.from.join("a")), read(w.from.join("b"))), ("other".into(), "mine".into()));
}

/// Scenario: The new name is in use
#[test]
fn name_in_use() {
    let w = World::new();
    write(w.from.join("a"), "a");
    write(w.from.join(".b"), "b");
    let _ = link_file("no such file", w.from.join("broken"));
    let before = snapshot(&w.from);
    for name in ["a", ".b", "broken"] {
        if gone(w.from.join(name)) {
            continue;
        }
        let in_use = Some(Error::NameInUse(name.into()));
        assert_eq!(w.engine().plan(rename(&w, "a", name)).err(), in_use);
        assert_eq!(w.engine().plan(new_folder(&w, name)).err(), in_use);
    }
    assert_eq!(snapshot(&w.from), before);
}

/// Scenario: The name is taken while the job starts
#[test]
fn name_is_taken_meanwhile() {
    let mut w = World::new();
    write(w.from.join("a"), "mine");
    let taken: PathBuf = w.from.join("b");
    let path = taken.clone();
    let take = once(move || write(&path, "other"));
    w.probe(move |name, _| {
        if name == "place.intended" {
            take();
        }
        None
    });
    let mut asked = 0;
    let report = w.run_with(rename(&w, "a", "b"), Options::default(), |_| {
        asked += 1;
        Answer::Skip
    });
    assert_eq!((asked, report.done()), (1, 0), "{report:#?}");
    assert_eq!((read(w.from.join("a")), read(taken)), ("mine".into(), "other".into()));

    let mut w = World::new();
    let path = w.from.join("dir");
    w.probe(move |name, _| {
        if name == "folder.intended" {
            write(path.join("inside"), "other");
        }
        None
    });
    let report = w.run(new_folder(&w, "dir"));
    assert_eq!(report.items[0].reason, Some(Reason::Exists));
    w.config.probe = ferro_core::Probe::default();
    assert!(!w.engine().history(1).expect("history")[0].can_undo, "it is not our folder");
    assert_eq!(read(w.from.join("dir/inside")), "other");
}

/// Scenario: Create a folder
/// Scenario: Undo a new folder
#[test]
fn create_and_undo_a_folder() {
    let w = World::new();
    fs::create_dir(w.root.join("usual")).expect("usual");
    let report = w.run(new_folder(&w, "My folder"));
    assert_eq!(report.done(), 1, "{report:#?}");
    let path = w.from.join("My folder");
    assert_eq!(report.items[0].target.as_ref(), Some(&path));
    let mode = |path: &PathBuf| details(&fs::metadata(path).expect("folder"));
    assert_eq!(mode(&path), mode(&w.root.join("usual")));
    assert_eq!(w.undo_last().done(), 1);
    assert!(gone(&path));
    assert_eq!(w.trashed().len(), 0);

    w.run(new_folder(&w, "My folder"));
    write(path.join("work"), "x");
    let report = w.undo_last();
    let item = &report.items[0];
    assert_eq!((item.status, &item.reason), (Status::Skipped, &Some(Reason::NotEmpty)));
    assert_eq!(read(path.join("work")), "x");
}

/// Scenario: A name that is not possible
#[test]
fn impossible_names() {
    let w = World::new();
    write(w.from.join("a"), "x");
    let before = snapshot(&w.root);
    for name in ["", ".", "..", "a/b", "/", "../up", "nul\0"] {
        let bad = Some(Error::BadName(OsString::from(name)));
        assert_eq!(w.engine().plan(rename(&w, "a", name)).err(), bad);
        assert_eq!(w.engine().plan(new_folder(&w, name)).err(), bad);
    }
    let long = "n".repeat(300);
    assert!(matches!(w.engine().plan(rename(&w, "a", &long)), Err(Error::Path { .. })));
    assert!(matches!(w.engine().plan(new_folder(&w, &long)), Err(Error::Path { .. })));
    let after = snapshot(&w.root);
    assert!(before.keys().all(|path| after.contains_key(path)));
    assert_eq!(walk(&w.from), [w.from.join("a")]);
}
