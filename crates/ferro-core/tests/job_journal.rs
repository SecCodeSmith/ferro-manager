//! Scenarios of the `job-journal` specification. Each test names its scenario.
//! The scenarios about killed processes are in `kill.rs`.
#![allow(missing_docs)]
mod common;

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::sync::mpsc;
use std::time::Duration;

use common::*;
use ferro_core::{Answer, Error, JobKind, JobState, Options, Outcome, Reason, Request, Status};
use rusqlite::Connection;

/// Scenario: Journal cannot be written
#[test]
fn journal_cannot_be_written() {
    let mut w = World::new();
    write(w.from.join("1"), "x");
    write(w.from.join("2"), "x");
    let full = std::sync::atomic::AtomicBool::new(false);
    w.probe(move |name, _| {
        if name == "place.done" {
            full.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        let hit = name == "journal.write" && full.load(std::sync::atomic::Ordering::SeqCst);
        hit.then_some(ENOSPC)
    });
    let report = w.run(w.copy(&["1", "2"]));
    let Outcome::Stopped(Error::Journal(text)) = &report.outcome else { panic!("{report:?}") };
    assert!(text.contains("No space left"), "{text}");
    assert_eq!(walk(&w.to), [w.to.join("1")], "the next step is not started");

    // With space again, the job is continued.
    w.config.probe = ferro_core::Probe::default();
    let engine = w.engine();
    let left = engine.recover().expect("recover");
    assert_eq!((left[0].finished, left[0].remaining), (1, 1));
    assert_eq!(engine.resume(left[0].id, Options::default()).expect("resume").wait().done(), 2);
    assert_eq!(read(w.to.join("2")), "x");
}

/// Scenario: Undo a copy
#[test]
fn undo_a_copy() {
    let w = World::new();
    build_tree(&w.from.join("tree"), 1);
    write(w.from.join("a"), "x");
    let before = snapshot(&w.from);
    w.run(w.copy(&["tree", "a"]));
    let copied = snapshot(&w.to);
    let report = w.undo_last();
    assert_eq!((report.done(), report.items.len()), (2, 2), "{report:#?}");
    assert_eq!(walk(&w.to).len(), 0);
    assert_eq!(snapshot(&w.from), before);
    // The copies are in trash and can be restored.
    assert_eq!(w.run(Request::Restore(w.trashed())).done(), 2);
    assert_eq!(snapshot(&w.to), copied);
}

/// Scenario: Undo a move
#[test]
fn undo_a_move() {
    for two_disks in [false, true] {
        for merge in [false, true] {
            let w = if two_disks { World::two_disks() } else { Some(World::new()) };
            let Some(w) = w else { return };
            build_tree(&w.from.join("tree"), 2);
            if merge {
                write(w.to.join("tree/there"), "before");
                write(w.to.join("tree/deep/there"), "before");
            }
            let before = (snapshot(&w.from), snapshot(&w.to));
            w.run(w.moving(&["tree"]));
            assert_eq!(walk(&w.from).len(), 0);
            let report = w.undo_last();
            assert_eq!(report.done(), report.items.len(), "{report:#?}");
            assert_eq!((snapshot(&w.from), snapshot(&w.to)), before);
            assert_eq!(w.trashed().len(), 0);
        }
    }
}

/// Scenario: Undo an overwrite
#[test]
fn undo_an_overwrite() {
    for moving in [false, true] {
        let w = World::new();
        write(w.from.join("a"), "new");
        write(w.to.join("a"), "old");
        let request = if moving { w.moving(&["a"]) } else { w.copy(&["a"]) };
        w.run_with(request, Options::default(), |_| Answer::Overwrite);
        w.undo_last();
        assert_eq!(read(w.to.join("a")), "old");
        assert_eq!(read(w.from.join("a")), "new");
        let trash: Vec<_> = w.trashed().iter().map(|entry| read(&entry.stored)).collect();
        assert_eq!(trash, if moving { vec![] } else { vec!["new"] });
    }
}

/// Scenario: Undo a delete
#[test]
fn undo_a_delete() {
    let w = World::new();
    build_tree(&w.from.join("tree"), 2);
    write(w.from.join("a"), "x");
    let before = snapshot(&w.from);
    w.run(Request::Trash(vec![w.from.join("tree"), w.from.join("a")]));
    assert_eq!(w.undo_last().done(), 2);
    assert_eq!(snapshot(&w.from), before);
    let history = w.engine().history(10).expect("history");
    assert_eq!(history[0].kind, JobKind::Undo);
    assert!(!history[0].can_undo && !history[1].can_undo, "one undo is enough");
    assert_eq!(w.engine().undo(history[1].id).err(), Some(Error::NoSuchJob));
}

/// Scenario: Copied file was edited
#[test]
fn copied_file_was_edited() {
    let w = World::new();
    write(w.from.join("dir/a"), "x");
    write(w.from.join("dir/b"), "x");
    w.run(w.copy(&["dir"]));
    write(w.to.join("dir/a"), "my new work");
    let report = w.undo_last();
    let edited = report.items.iter().find(|i| i.source.ends_with("a")).expect("item");
    assert_eq!((edited.status, &edited.reason), (Status::Skipped, &Some(Reason::Changed)));
    assert_eq!(read(w.to.join("dir/a")), "my new work");
    assert!(gone(w.to.join("dir/b")));
}

/// Scenario: Folder has new files
#[test]
fn folder_has_new_files() {
    let w = World::new();
    write(w.from.join("dir/sub/a"), "x");
    w.run(w.copy(&["dir"]));
    write(w.to.join("dir/new"), "my new work");
    let report = w.undo_last();
    assert_eq!(walk(&w.to).len(), 2);
    assert_eq!(read(w.to.join("dir/new")), "my new work");
    assert!(report.items.iter().any(|item| item.reason == Some(Reason::NotEmpty)));
}

#[test]
fn undo_does_not_overwrite_an_item_at_the_original_path() {
    let w = World::new();
    write(w.from.join("a"), "old");
    w.run(w.moving(&["a"]));
    write(w.from.join("a"), "new");
    let report = w.undo_last();
    assert_eq!(report.items[0].reason, Some(Reason::Exists));
    assert_eq!((read(w.from.join("a")), read(w.to.join("a"))), ("new".into(), "old".into()));
}

/// Scenario: Second window opens during a job
#[test]
fn second_window_opens_during_a_job() {
    let mut w = World::new();
    write(w.from.join("a"), bytes(1, 3 << 20));
    let (reached, at_chunk) = mpsc::channel();
    let (go, wait) = mpsc::channel::<()>();
    let wait = std::sync::Mutex::new(wait);
    w.probe(move |name, _| {
        if name == "temp.written" {
            let _ = reached.send(());
            let _ = wait.lock().expect("lock").recv_timeout(Duration::from_secs(20));
        }
        None
    });
    let engine = w.engine();
    let job = engine.start(w.plan(w.copy(&["a"])), Options::default()).expect("start");
    at_chunk.recv().expect("written");

    let second = ferro_core::Engine::open(ferro_core::Config {
        probe: ferro_core::Probe::default(),
        ..w.config.clone()
    })
    .expect("second");
    assert!(second.recover().expect("recover").is_empty());
    assert_eq!(second.history(1).expect("history")[0].state, JobState::Running);
    assert_eq!(second.resume(job.id(), Options::default()).err(), Some(Error::JobInUse));
    assert_eq!(second.undo(job.id()).err(), Some(Error::JobInUse));
    // Both can use the journal at the same time.
    write(w.from.join("b"), "x");
    let plan = second.plan(w.copy(&["b"])).expect("plan");
    assert_eq!(second.start(plan, Options::default()).expect("start").wait().done(), 1);

    go.send(()).expect("go");
    assert_eq!(job.wait().done(), 1);
}

/// Scenario: Journal is created
#[test]
fn journal_is_created() {
    let w = World::new();
    write(w.from.join("a"), "the secret content");
    w.run(w.copy(&["a"]));
    let mode = |path: &std::path::Path| fs::metadata(path).expect("meta").mode() & 0o777;
    assert_eq!(mode(&w.config.state_dir), 0o700);
    for path in walk(&w.config.state_dir) {
        if path.is_file() {
            assert_eq!(mode(&path), 0o600, "{}", path.display());
            let data = fs::read(&path).expect("read");
            assert!(!data.windows(10).any(|part| part == b"the secret"));
        }
    }
}

/// Scenario: Old jobs
#[test]
fn old_jobs() {
    let w = World::new();
    for name in ["1", "2", "3"] {
        write(w.from.join(name), "x");
        w.run(w.copy(&[name]));
    }
    let ids: Vec<i64> = w.engine().history(9).expect("history").iter().map(|j| j.id).collect();
    let db = Connection::open(w.config.state_dir.join("journal.db")).expect("open");
    let day = 24 * 60 * 60 * 1000;
    let age = |id: i64, days: i64, state: i64| {
        db.execute(
            "UPDATE jobs SET finished = finished - ?2, state = ?3 WHERE id = ?1",
            (id, days * day, state),
        )
        .expect("age");
    };
    age(ids[0], 31, 1);
    age(ids[1], 29, 1);
    age(ids[2], 31, 3); // unfinished
    let left: Vec<i64> = w.engine().history(9).expect("history").iter().map(|j| j.id).collect();
    assert_eq!(left, ids[1..]);
    let rows: i64 = db
        .query_row("SELECT count(*) FROM steps WHERE job = ?1", [ids[0]], |r| r.get(0))
        .expect("count");
    assert_eq!(rows, 0);
}

#[test]
fn a_given_up_job_can_be_undone() {
    let mut w = World::new();
    write(w.from.join("1"), "x");
    write(w.from.join("2"), "x");
    let first = std::sync::atomic::AtomicUsize::new(0);
    w.probe(move |name, _| {
        let count = first
            .fetch_add(usize::from(name == "journal.write"), std::sync::atomic::Ordering::SeqCst);
        (name == "journal.write" && count >= 3).then_some(ENOSPC)
    });
    w.run(w.copy(&["1", "2"]));
    w.config.probe = ferro_core::Probe::default();
    let engine = w.engine();
    let id = engine.recover().expect("recover")[0].id;
    engine.dismiss(id).expect("dismiss");
    assert!(engine.recover().expect("recover").is_empty());
    assert_eq!(engine.history(1).expect("history")[0].state, JobState::Cancelled);
    engine.undo(id).expect("undo").wait();
    assert_eq!(walk(&w.to).len(), 0);
    assert_eq!(walk(&w.from).len(), 2);
}
