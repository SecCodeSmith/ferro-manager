//! Scenarios of the `rename-many` specification. Each test names its scenario.
#![allow(missing_docs)]
mod common;

use std::ffi::OsStr;

use common::*;
use ferro_core::{Answer, Error, JobKind, Options, Reason, Request, Status, order_renames};

fn rename(w: &World, names: &[(&str, &str)]) -> Request {
    let names = names.iter().map(|(old, new)| (old.into(), new.into())).collect();
    Request::RenameMany { folder: w.from.clone(), names }
}

/// Files whose content is their first name.
fn world(names: &[&str]) -> World {
    let w = World::new();
    names.iter().for_each(|name| write(w.from.join(name), name));
    w
}

fn contents(w: &World, names: &[&str]) -> Vec<String> {
    names.iter().map(|name| read(w.from.join(name))).collect()
}

/// Scenario: Undo several new names
#[test]
fn undo_several_new_names() {
    let w = world(&["a", "b", "same"]);
    build_tree(&w.from.join("tree"), 3);
    let _ = link_file("no such file", w.from.join("link"));
    let before = snapshot(&w.from);
    let mut names = vec![("a", "1"), ("b", "2"), ("same", "same"), ("tree", "3")];
    if !gone(w.from.join("link")) {
        names.push(("link", "4")); // exFAT has no links
    }
    let report = w.run(rename(&w, &names));
    assert_eq!((report.done(), report.items.len()), (names.len() - 1, names.len() - 1));
    assert_eq!(contents(&w, &["1", "2", "same"]), ["a", "b", "same"]);
    assert!(w.from.join("3/one.txt").exists() && gone(w.from.join("a")));
    let history = w.engine().history(2).expect("history");
    assert_eq!(history.len(), 1, "it is one job");
    assert_eq!((history[0].kind, &history[0].target), (JobKind::Rename, &None));
    assert!(history[0].can_undo);
    assert_eq!(w.undo_last().done(), names.len() - 1);
    assert_eq!(snapshot(&w.from), before);
}

/// Scenario: A chain of names
#[test]
fn chain_of_names() {
    let w = world(&["1", "2", "3"]);
    for names in [[("1", "2"), ("2", "3"), ("3", "4")], [("3", "4"), ("1", "2"), ("2", "3")]] {
        assert_eq!(w.run(rename(&w, &names)).done(), 3);
        assert_eq!(contents(&w, &["2", "3", "4"]), ["1", "2", "3"]);
        assert!(gone(w.from.join("1")));
        assert_eq!(w.undo_last().done(), 3);
        assert_eq!(contents(&w, &["1", "2", "3"]), ["1", "2", "3"]);
        assert!(gone(w.from.join("4")));
    }
}

/// Scenario: Two items swap their names
/// Scenario: Mistakes in the new names
#[test]
fn refused_names() {
    let w = world(&["1", "2", "3", ".hidden"]);
    let before = snapshot(&w.from);
    let plan = |names: &[(&str, &str)]| w.engine().plan(rename(&w, names)).err();
    assert_eq!(plan(&[("1", "2"), ("2", "1")]), Some(Error::NamesInCircle("1".into())));
    let circle = plan(&[("3", "x"), ("1", "2"), ("2", "4"), ("4", "1")]);
    assert_eq!(circle, Some(Error::NamesInCircle("1".into())));
    assert_eq!(plan(&[("1", "x"), ("2", "x")]), Some(Error::SameNewName("x".into())));
    assert_eq!(plan(&[("1", "x"), ("2", "3")]), Some(Error::NameInUse("3".into())));
    assert_eq!(plan(&[("1", ".hidden")]), Some(Error::NameInUse(".hidden".into())));
    // An item that keeps its name is in the way too.
    assert_eq!(plan(&[("1", "2"), ("2", "2")]), Some(Error::NameInUse("2".into())));
    for bad in ["", "..", "a/b"] {
        assert_eq!(plan(&[("1", "x"), ("2", bad)]), Some(Error::BadName(bad.into())));
    }
    assert_eq!(plan(&[("../from/1", "x")]), Some(Error::BadName("../from/1".into())));
    assert!(matches!(plan(&[("gone", "x")]), Some(Error::Path { .. })));
    assert!(matches!(plan(&[("1", &"n".repeat(300))]), Some(Error::Path { .. })));
    assert_eq!(snapshot(&w.from), before);
}

/// Scenario: A new name is taken meanwhile
#[test]
fn name_is_taken_meanwhile() {
    for first_is_taken in [true, false] {
        let mut w = world(&["1", "2", "3"]);
        let path = w.from.join("new");
        let take = once(move || write(&path, "other"));
        if first_is_taken {
            // After the worker looked at the name, and just before the rename.
            w.probe(move |name, _| {
                if name == "place.intended" {
                    take();
                }
                None
            });
        }
        let engine = w.engine();
        let plan = w.plan(rename(&w, &[("1", "2"), ("2", "new"), ("3", "4")]));
        if !first_is_taken {
            write(w.from.join("new"), "other");
        }
        // This answer is for copies. Here it would put "2" into the trash.
        let options = Options { on_conflict: Some(Answer::Overwrite), ..Options::default() };
        let job = engine.start(plan, options).expect("start");
        let report = drive(&job, |q| panic!("unexpected question {q:?}"));
        assert_eq!((report.done(), report.failed()), (1, 2), "{report:#?}");
        let failed = report.items.iter().filter(|item| item.status == Status::Failed);
        failed.for_each(|item| assert_eq!(item.reason, Some(Reason::Exists)));
        assert_eq!(contents(&w, &["1", "2", "new", "4"]), ["1", "2", "other", "3"]);
        assert_eq!(w.trashed().len(), 0);
        assert_eq!(w.undo_last().done(), 1);
        assert_eq!(contents(&w, &["1", "2", "3", "new"]), ["1", "2", "3", "other"]);
    }
}

/// An old name that is in use again stops only the items that need it.
/// Scenario: Undo several new names
#[test]
fn undo_does_not_replace() {
    let w = world(&["1", "2", "3"]);
    w.run(rename(&w, &[("1", "2"), ("2", "new"), ("3", "4")]));
    write(w.from.join("1"), "other");
    let report = w.undo_last();
    assert_eq!((report.done(), report.skipped()), (1, 2), "{report:#?}");
    assert_eq!(contents(&w, &["1", "2", "new", "3"]), ["other", "1", "2", "3"]);
}

/// The names that the caller knows are checked without the disk.
#[test]
fn known_names() {
    let names = |pairs: &[(&str, &str)]| -> Vec<_> {
        pairs.iter().map(|(old, new)| (old.into(), new.into())).collect()
    };
    let others = ["a", "b", "c"].map(OsStr::new);
    let order = |pairs: &[(&str, &str)]| order_renames(&names(pairs), &mut others.into_iter());
    assert_eq!(order(&[("a", "b"), ("b", "x")]), Ok(vec![1, 0]));
    assert_eq!(order(&[("a", "a"), ("b", "B2")]), Ok(vec![1]));
    assert_eq!(order(&[("a", "c")]), Err(Error::NameInUse("c".into())));
    let many: Vec<_> =
        (0..50_000).map(|n| (format!("{n}").into(), format!("{}", n + 1).into())).collect();
    let order = order_renames(&many, &mut std::iter::empty()).expect("order");
    assert!(order.iter().rev().copied().eq(0..50_000));
}

#[cfg(windows)]
/// Only the case of the names changes.
#[test]
fn case_changes() {
    let w = world(&["a.txt", "b.txt"]);
    let pairs = [("a.txt", "A.TXT"), ("b.txt", "B.TXT")];
    let report = w.run(rename(&w, &pairs));
    // Wine cannot change the case of a name.
    assert!(report.done() == 2 || is_wine());
}
