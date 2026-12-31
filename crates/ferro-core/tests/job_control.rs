//! Scenarios of the `job-control` specification. Each test names its scenario.
#![allow(missing_docs)]
mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use common::*;
use ferro_core::{Answer, Error, Event, Options, Outcome, Phase, Probe, Question, Reason, Status};

/// Scenario: Plan a folder copy
#[test]
fn plan_a_folder_copy() {
    let w = World::new();
    write(w.from.join("a/1"), "12345");
    write(w.from.join("a/b/2"), "123");
    write(w.to.join("a/1"), "old");
    let before = (snapshot(&w.from), snapshot(&w.to));
    let plan = w.plan(w.copy(&["a"]));
    assert_eq!((plan.file_count(), plan.item_count(), plan.total_bytes), (2, 4, 8));
    assert_eq!(plan.conflicts.len(), 1);
    assert_eq!(plan.conflicts[0].target, w.to.join("a/1"));
    assert!(plan.problems.is_empty());
    assert_eq!((snapshot(&w.from), snapshot(&w.to)), before);
}

/// Scenario: Not enough space
#[test]
fn not_enough_space() {
    let w = World::new();
    let file = fs::File::create(w.from.join("huge")).expect("create");
    let plan = w.plan(w.copy(&["huge"]));
    assert!(!plan.lacks_space());
    if file.set_len(15 << 40).is_err() {
        return;
    }
    assert!(w.plan(w.copy(&["huge"])).lacks_space());
}

/// Scenario: Large file
///
/// 200 MB with a slow disk stand in for more than 1 GB. `FERRO_TEST_LARGE` uses the real size.
#[test]
fn large_file() {
    let mut w = World::new();
    let size = if std::env::var_os("FERRO_TEST_LARGE").is_some() { 1100 << 20 } else { 200 << 20 };
    write(w.from.join("big"), bytes(1, size));
    w.probe(|name, _| {
        if name == "copy.chunk" {
            std::thread::sleep(Duration::from_millis(5));
        }
        None
    });
    let engine = w.engine();
    let plan = w.plan(w.copy(&["big"]));
    let before = Instant::now();
    let job = engine.start(plan, Options::default()).expect("start");
    assert!(before.elapsed() < Duration::from_millis(500), "start must return at once");
    let (mut last, mut changed, mut longest) = (0, Instant::now(), Duration::ZERO);
    while job.report().is_none() {
        let now = job.progress().bytes_done;
        if now != last {
            longest = longest.max(changed.elapsed());
            (last, changed) = (now, Instant::now());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(job.progress().bytes_done, size as u64);
    assert!(longest < Duration::from_millis(500), "no progress for {longest:?}");
}

/// Scenario: Interface stops reading progress
#[test]
fn interface_stops_reading_progress() {
    let w = World::new();
    for i in 0..200 {
        write(w.from.join(format!("dir/{i}")), "x");
    }
    let engine = w.engine();
    let job = engine.start(w.plan(w.copy(&["dir"])), Options::default()).expect("start");
    assert_eq!(job.wait().done(), 201);
    // Progress is one slot, not a queue: only the end is waiting.
    assert_eq!(job.try_event(), Some(Event::Ended));
    assert_eq!(job.try_event(), None);
}

/// Scenario: Pause and continue
#[test]
fn pause_and_continue() {
    let mut w = World::new();
    write(w.from.join("a"), bytes(3, 6 << 20));
    let (reached, at_chunk) = mpsc::channel();
    w.probe(move |name, _| {
        if name == "copy.chunk" {
            let _ = reached.send(());
            std::thread::sleep(Duration::from_millis(30));
        }
        None
    });
    let engine = w.engine();
    let job = engine.start(w.plan(w.copy(&["a"])), Options::default()).expect("start");
    at_chunk.recv().expect("chunk");
    job.pause();
    let asked = Instant::now();
    while job.progress().phase != Phase::Paused {
        assert!(asked.elapsed() < Duration::from_secs(1), "too slow");
        std::thread::sleep(Duration::from_millis(5));
    }
    let bytes_done = job.progress().bytes_done;
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(job.progress().bytes_done, bytes_done);
    assert!(bytes_done < 6 << 20);
    job.resume();
    assert_eq!(job.wait().done(), 1);
    assert_eq!(fs::read(w.to.join("a")).expect("copy"), bytes(3, 6 << 20));
}

/// Scenario: Cancel
#[test]
fn cancel() {
    let mut w = World::new();
    for name in ["1", "2", "3"] {
        write(w.from.join(name), bytes(1, 2 << 20));
    }
    let (reached, second) = mpsc::channel();
    w.probe(move |name, path| {
        if name == "copy.chunk" && path.to_string_lossy().ends_with("-1.part") {
            let _ = reached.send(());
            std::thread::sleep(Duration::from_millis(100));
        }
        None
    });
    let engine = w.engine();
    let job = engine.start(w.plan(w.copy(&["1", "2", "3"])), Options::default()).expect("start");
    second.recv().expect("second file");
    let asked = Instant::now();
    job.cancel();
    let report = job.wait();
    assert!(asked.elapsed() < Duration::from_secs(1));
    assert_eq!(report.outcome, Outcome::Cancelled);
    let states: Vec<_> = report.items.iter().map(|i| i.status).collect();
    assert_eq!(states, [Status::Done, Status::Skipped, Status::Skipped]);
    assert_eq!(report.items[1].reason, Some(Reason::Cancelled));
    assert_eq!(walk(&w.to), [w.to.join("1")]);
}

/// Scenario: One file cannot be read
#[test]
fn one_file_cannot_be_read() {
    if is_root() {
        return;
    }
    let w = World::new();
    for i in 0..10 {
        write(w.from.join(format!("dir/{i}")), "x");
    }
    let secret = w.from.join("dir/4");
    fs::set_permissions(&secret, PermissionsExt::from_mode(0o0)).expect("mode");
    assert_eq!(w.plan(w.copy(&["dir"])).problems[0].path, secret);
    let report = w.run(w.copy(&["dir"]));
    assert_eq!((report.done(), report.failed()), (10, 1)); // nine files and the folder
    let failed = report.items.iter().find(|i| i.status == Status::Failed).expect("failed");
    assert_eq!((&failed.source, &failed.reason), (&secret, &Some(Reason::Permission)));
    assert_eq!(walk(&w.to).len(), 10);
}

/// Scenario: Target folder cannot be written
#[test]
fn target_folder_cannot_be_written() {
    if is_root() {
        return;
    }
    let w = World::new();
    write(w.from.join("a"), "x");
    fs::set_permissions(&w.to, PermissionsExt::from_mode(0o555)).expect("mode");
    let result = w.engine().plan(w.copy(&["a"]));
    assert_eq!(result.err(), Some(Error::TargetNotWritable(w.to.clone())));
    assert_eq!(walk(&w.to).len(), 0);
}

/// Scenario: Space is freed
#[test]
fn space_is_freed() {
    let mut w = World::new();
    for name in ["1", "2", "3"] {
        write(w.from.join(name), name);
    }
    let full = Arc::new(AtomicBool::new(true));
    let disk = Arc::clone(&full);
    w.probe(move |name, path| {
        let second = path.to_string_lossy().ends_with("-1.part");
        (name == "copy.chunk" && second && disk.load(Ordering::SeqCst)).then_some(ENOSPC)
    });
    let engine = w.engine();
    let job = engine.start(w.plan(w.copy(&["1", "2", "3"])), Options::default()).expect("start");
    let event = job.next_event(Duration::from_secs(10));
    assert!(matches!(event, Some(Event::Question(Question::DiskFull(_)))));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!((job.progress().phase, job.progress().items_done), (Phase::Waiting, 1));
    full.store(false, Ordering::SeqCst);
    job.resume();
    assert_eq!(job.wait().done(), 3);
    assert_eq!(walk(&w.to).len(), 3);
}

/// Scenario: Space is freed (with a real small disk, see `scripts/test-filesystems.sh`)
#[test]
fn space_is_freed_on_a_real_disk() {
    let Some(disk) = std::env::var_os("FERRO_TEST_SMALL_DISK") else { return };
    let mut w = World::new();
    w.to = std::path::PathBuf::from(disk).canonicalize().expect("disk");
    write(w.to.join("filler"), bytes(1, 3 << 20));
    for name in ["1", "2", "3"] {
        write(w.from.join(name), bytes(9, 1 << 20));
    }
    let plan = w.plan(w.copy(&["1", "2", "3"]));
    assert!(plan.lacks_space());
    let mut asked = 0;
    let report = w.run_with(w.copy(&["1", "2", "3"]), Options::default(), |q| {
        assert!(matches!(q, Question::DiskFull(_)), "{q:?}");
        no_temporary_files(&w.to);
        fs::remove_file(w.to.join("filler")).expect("free");
        asked += 1;
        Answer::Retry
    });
    assert_eq!((asked, report.done()), (1, 3));
    for name in ["1", "2", "3"] {
        assert!(fs::read(w.to.join(name)).expect("copy") == bytes(9, 1 << 20));
        fs::remove_file(w.to.join(name)).expect("clean");
    }
}

/// Scenario: Source was replaced after planning
#[test]
fn source_was_replaced_after_planning() {
    let w = World::new();
    let requests = [
        w.copy(&["a"]),
        w.moving(&["a"]),
        ferro_core::Request::Trash(vec![w.from.join("a")]),
        ferro_core::Request::Delete(vec![w.from.join("a")]),
    ];
    for request in requests {
        write(w.from.join("a"), "planned");
        let engine = w.engine();
        let plan = engine.plan(request).expect("plan");
        write(w.from.join("b"), "another");
        fs::rename(w.from.join("b"), w.from.join("a")).expect("replace");
        let options = Options { confirmed_items: Some(1), ..Options::default() };
        let report = engine.start(plan, options).expect("start").wait();
        assert_eq!(report.items[0].reason, Some(Reason::Changed));
        assert_eq!(read(w.from.join("a")), "another");
        assert_eq!((walk(&w.to).len(), w.trashed().len()), (0, 0));
    }
}

/// Scenario: Mixed result
#[test]
fn mixed_result() {
    let mut w = World::new();
    for name in ["dir/1", "dir/2", "dir/3", "dir/sub/4", "dir/sub/5"] {
        write(w.from.join(name), "new");
    }
    write(w.to.join("dir/2"), "old");
    w.probe(|name, path| (name == "folder.intended" && path.ends_with("sub")).then_some(EPERM));
    let planned = w.plan(w.copy(&["dir"])).item_count();
    let report = w.run_with(w.copy(&["dir"]), Options::default(), |_| Answer::Skip);
    assert_eq!(report.done() + report.skipped() + report.failed(), planned);
    assert_eq!((report.done(), report.skipped(), report.failed()), (3, 3, 1));
    for item in report.items {
        assert_eq!(item.reason.is_none(), item.status == Status::Done, "{item:?}");
    }
}

#[test]
fn an_answer_for_all_is_used_for_later_questions() {
    let w = World::new();
    for name in ["1", "2", "3"] {
        write(w.from.join(name), "new");
        write(w.to.join(name), "old");
    }
    let engine = w.engine();
    let job = engine.start(w.plan(w.copy(&["1", "2", "3"])), Options::default()).expect("start");
    assert!(matches!(job.next_event(Duration::from_secs(10)), Some(Event::Question(_))));
    assert!(!job.answer(Answer::Proceed, true), "does not fit the question");
    assert!(job.answer(Answer::Overwrite, true));
    assert_eq!(job.next_event(Duration::from_secs(10)), Some(Event::Ended));
    assert_eq!(read(w.to.join("3")), "new");
}

#[test]
fn a_dropped_job_goes_on_and_skips_questions() {
    let mut w = World::new();
    write(w.from.join("1"), "new");
    write(w.from.join("2"), "new");
    write(w.to.join("1"), "old");
    let (ended, wait) = mpsc::channel();
    w.config.probe = Probe::new(move |name, path| {
        if name == "place.done" && path.to_string_lossy().contains("-1.part") {
            let _ = ended.send(());
        }
        None
    });
    let engine = w.engine();
    drop(engine.start(w.plan(w.copy(&["1", "2"])), Options::default()).expect("start"));
    wait.recv_timeout(Duration::from_secs(10)).expect("second file");
    assert_eq!((read(w.to.join("1")), read(w.to.join("2"))), ("old".into(), "new".into()));
}
