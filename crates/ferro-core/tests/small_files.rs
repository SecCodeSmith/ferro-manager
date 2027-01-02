//! Scenarios for many small files, which are copied in groups. Each test names its scenario.
#![allow(missing_docs)]
mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use common::*;
use ferro_core::{Answer, Error, Options, Outcome, Question, Reason, Status};

const FILES: u64 = 40;

fn name(i: u64) -> String {
    format!("dir/{}/{i:02}", i % 4)
}

/// 40 files in 4 folders, so that one group has files of several folders.
fn world() -> World {
    let w = World::new();
    for i in 0..FILES {
        write(w.from.join(name(i)), bytes(i, 3000 + i as usize));
    }
    w
}

fn assert_copied(w: &World, i: u64) {
    let copy = fs::read(w.to.join(name(i))).unwrap_or_else(|e| panic!("{i}: {e}"));
    assert!(copy == bytes(i, 3000 + i as usize), "{i}");
}

fn files(w: &World) -> Vec<PathBuf> {
    walk(&w.to).into_iter().filter(|path| path.is_file()).collect()
}

/// Scenario: Many small files
#[test]
fn many_small_files() {
    let mut w = world();
    let writes = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&writes);
    w.probe(move |name, _| {
        count.fetch_add(usize::from(name == "journal.write"), Ordering::SeqCst);
        None
    });
    let report = w.run(w.copy(&["dir"]));
    assert_eq!((report.done(), report.outcome), (45, Outcome::Finished));
    assert_eq!(snapshot(&w.to), snapshot(&w.from), "content and details");
    // The job, 5 folders, 2 steps of the group and the end.
    assert!(writes.load(Ordering::SeqCst) <= 10, "{writes:?} journal writes");
    assert_eq!(w.undo_last().done(), 1);
    assert_eq!(walk(&w.to).len(), 0);
}

/// Scenario: One file of a group has a difficulty
#[test]
fn names_in_use_are_still_asked() {
    for answer in [Answer::Skip, Answer::KeepBoth, Answer::Overwrite] {
        let w = world();
        write(w.to.join(name(9)), "old");
        let mut asked = 0;
        let report = w.run_with(w.copy(&["dir"]), Options::default(), |question| {
            assert!(matches!(question, Question::Conflict { .. }), "{question:?}");
            asked += 1;
            answer
        });
        assert_eq!((asked, report.failed()), (1, 0));
        assert_eq!(report.skipped(), usize::from(answer == Answer::Skip));
        (0..FILES).filter(|i| *i != 9).for_each(|i| assert_copied(&w, i));
        let is_old = fs::read(w.to.join(name(9))).expect("file") == b"old";
        assert_eq!(is_old, answer != Answer::Overwrite);
    }
}

/// Scenario: One file of a group has a difficulty
#[test]
fn a_name_that_another_program_takes_is_not_replaced() {
    let mut w = world();
    w.probe(|step, path| {
        if step == "place.intended" && path.ends_with(name(9)) {
            fs::write(path, "foreign").expect("write");
        }
        None
    });
    let report = w.run_with(w.copy(&["dir"]), Options::default(), |_| Answer::Skip);
    assert_eq!((report.done(), report.skipped()), (44, 1));
    assert_eq!(read(w.to.join(name(9))), "foreign");
    no_temporary_files(&w.to);
}

/// Scenario: One file of a group has a difficulty
#[test]
fn a_file_that_cannot_be_copied_does_not_stop_the_others() {
    let mut w = world();
    w.probe(|step, path| {
        (step == "details.attribute" || step == "temp.flushed" || step == "temp.created")
            .then(|| path.to_string_lossy().contains("-7.part"))
            .filter(|hit| *hit)
            .map(|_| EPERM)
    });
    let report = w.run(w.copy(&["dir"]));
    assert_eq!((report.done(), report.failed()), (44, 1));
    let progress = report.items.iter().filter(|item| item.status == Status::Failed).count();
    assert_eq!(progress, 1);
    no_temporary_files(&w.to);
}

/// Scenario: Disk becomes full
#[test]
fn a_full_disk_keeps_the_finished_files_of_a_group() {
    let mut w = world();
    let full = Arc::new(AtomicBool::new(true));
    let disk = Arc::clone(&full);
    w.probe(move |step, path| {
        let late = ["-30.part", "-31.part"].iter().any(|end| path.to_string_lossy().ends_with(end));
        (step == "copy.chunk" && late && disk.load(Ordering::SeqCst)).then_some(ENOSPC)
    });
    let report = w.run_with(w.copy(&["dir"]), Options::default(), |question| {
        assert!(matches!(question, Question::DiskFull(_)), "{question:?}");
        assert!(files(&w).len() > 20, "the finished files have their names");
        no_temporary_files(&w.to);
        full.store(false, Ordering::SeqCst);
        Answer::Retry
    });
    assert_eq!((report.done(), report.failed()), (45, 0));
    (0..FILES).for_each(|i| assert_copied(&w, i));
}

/// Scenario: No safe rename
#[test]
fn a_disk_without_a_safe_rename_asks_once() {
    let mut w = world();
    w.probe(|step, _| match step {
        "rename.exclusive" => Some(EINVAL),
        "rename.link" => Some(EPERM),
        _ => None,
    });
    let engine = w.engine();
    let job = engine.start(w.plan(w.copy(&["dir"])), Options::default()).expect("start");
    let wait = std::time::Duration::from_secs(10);
    let event = job.next_event(wait);
    assert!(
        matches!(event, Some(ferro_core::Event::Question(Question::NoSafeRename(_)))),
        "{event:?}"
    );
    assert!(job.answer(Answer::Proceed, true));
    assert_eq!(job.next_event(wait), Some(ferro_core::Event::Ended));
    assert_eq!(job.wait().done(), 45);
    (0..FILES).for_each(|i| assert_copied(&w, i));
}

/// Scenario: Journal cannot be written
#[test]
fn no_file_of_a_group_gets_its_name_before_the_journal_knows_it() {
    // The job, 5 folders and the temporary files are stored. The names are not.
    for good_writes in 1..9 {
        let mut w = world();
        let count = AtomicUsize::new(0);
        w.probe(move |step, _| {
            let hit =
                step == "journal.write" && count.fetch_add(1, Ordering::SeqCst) >= good_writes;
            hit.then_some(ENOSPC)
        });
        let report = w.run(w.copy(&["dir"]));
        assert!(matches!(report.outcome, Outcome::Stopped(Error::Journal(_))), "{good_writes}");
        let expected = if good_writes < 8 { 0 } else { FILES as usize };
        let mut named = files(&w);
        named.retain(|path| !path.to_string_lossy().contains(".part"));
        assert_eq!(named.len(), expected, "{good_writes} writes");

        w.config.probe = ferro_core::Probe::default();
        let engine = w.engine();
        let left = engine.recover().expect("recover");
        no_temporary_files(&w.to);
        let report = engine.resume(left[0].id, Options::default()).expect("resume").wait();
        assert_eq!(report.failed(), 0, "{report:#?}");
        assert_eq!(snapshot(&w.to), snapshot(&w.from), "{good_writes} writes");
    }
}

/// Scenario: Copy is cancelled
#[test]
fn cancel_in_a_group() {
    for stop in ["temp.written", "temp.flushed"] {
        let mut w = world();
        let (reached, half) = std::sync::mpsc::channel();
        w.probe(move |step, path| {
            if step == stop && path.to_string_lossy().ends_with("-20.part") {
                let _ = reached.send(());
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            None
        });
        let engine = w.engine();
        let job = engine.start(w.plan(w.copy(&["dir"])), Options::default()).expect("start");
        half.recv().expect("half");
        job.cancel();
        let report = job.wait();
        assert_eq!(report.outcome, Outcome::Cancelled);
        assert_eq!(files(&w), Vec::<PathBuf>::new(), "{stop}");
        assert_eq!(job.progress().bytes_done, 0);
        let skipped = report.items.iter().filter(|i| i.reason == Some(Reason::Cancelled)).count();
        assert_eq!(skipped, FILES as usize);
    }
}

/// Scenario: Killed at any point
///
/// Another program took the name and the person skipped the file. If the job dies then, recovery
/// must not take the foreign file for the copy.
#[test]
fn a_foreign_file_is_not_taken_for_the_copy_after_a_crash() {
    let mut w = World::new();
    write(w.from.join("a"), "mine");
    let taken = Arc::new(AtomicBool::new(false));
    w.probe(move |step, path| {
        if step == "place.intended" {
            fs::write(path, "foreign").expect("write");
            taken.store(true, Ordering::SeqCst);
        }
        (step == "journal.write" && taken.load(Ordering::SeqCst)).then_some(ENOSPC)
    });
    let report = w.run_with(w.copy(&["a"]), Options::default(), |_| Answer::Skip);
    assert!(matches!(report.outcome, Outcome::Stopped(_)), "{report:?}");
    w.config.probe = ferro_core::Probe::default();
    let left = w.engine().recover().expect("recover");
    assert_eq!((left[0].finished, left[0].remaining), (0, 1));
    assert_eq!(read(w.to.join("a")), "foreign");
    no_temporary_files(&w.to);
}
