//! Scenarios of the `file-deletion` specification. Each test names its scenario.
#![allow(missing_docs)]
mod common;

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
#[cfg(unix)]
use std::path::PathBuf;

use common::*;
use ferro_core::{Answer, Error, Kind, Options, Outcome, Question, Reason, Request, Status};

#[cfg(unix)]
fn user() -> u32 {
    rustix::process::geteuid().as_raw()
}

#[cfg(unix)]
/// A real mount point whose top folder may be changed, and a home on another file system.
fn mounted_disk() -> Option<(World, PathBuf, std::sync::MutexGuard<'static, ()>)> {
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let base = PathBuf::from(std::env::var_os("FERRO_TEST_MOUNT")?);
    let guard = ONE_AT_A_TIME.lock().expect("lock");
    Some((World::in_dir(tempfile::tempdir_in("/dev/shm").expect("home")), base, guard))
}

/// Scenario: File in the home folder
#[cfg(unix)]
#[test]
fn file_in_the_home_folder() {
    let w = World::new();
    let file = w.from.join("my file.txt");
    write(&file, "x");
    assert_eq!(w.run(Request::Trash(vec![file.clone()])).done(), 1);
    assert!(gone(&file));
    let info = read(w.config.home_trash.join("info/my file.txt.trashinfo"));
    let mut lines = info.lines();
    assert_eq!(lines.next(), Some("[Trash Info]"));
    let path = lines.next().expect("path");
    assert!(path.starts_with("Path=/") && path.ends_with("/from/my%20file.txt"), "{path}");
    let date = lines.next().and_then(|l| l.strip_prefix("DeletionDate=")).expect("date");
    assert_eq!((date.len(), &date[4..5], &date[10..11]), (19, "-", "T"));
    assert_eq!(read(w.config.home_trash.join("files/my file.txt")), "x");
    assert_eq!(fs::metadata(&w.config.home_trash).expect("trash").mode() & 0o777, 0o700);
}

/// Scenario: File on another file system
#[cfg(unix)]
#[test]
fn file_on_another_file_system() {
    // A real mount point is needed here, because the trash belongs to its top folder.
    let Some((w, base, _guard)) = mounted_disk() else { return };
    let base = base.canonicalize().expect("mount");
    let file = base.join("ferro-trash-test");
    write(&file, "x");
    let inode = fs::metadata(&file).expect("meta").ino();
    assert_eq!(w.run(Request::Trash(vec![file.clone()])).done(), 1);
    let trash = base.join(format!(".Trash-{}", user()));
    let stored = trash.join("files/ferro-trash-test");
    assert_eq!(fs::metadata(&stored).expect("stored").ino(), inode);
    let info = read(trash.join("info/ferro-trash-test.trashinfo"));
    assert!(info.contains("\nPath=ferro-trash-test\n"), "{info}");
    assert!(gone(w.config.home_trash.join("files")));

    let entries = w.engine().trash(std::slice::from_ref(&base));
    assert_eq!(entries[0].original, file);
    assert_eq!(w.run(Request::Restore(entries)).done(), 1);
    assert_eq!(read(&file), "x");
    fs::remove_file(&file).expect("clean");
}

/// Scenario: Unsafe shared trash
#[cfg(unix)]
#[test]
fn unsafe_shared_trash() {
    let Some((w, base, _guard)) = mounted_disk() else { return };
    let base = base.canonicalize().expect("mount").join(".Trash");
    let trash_file = |expected: &str| {
        let file = base.parent().expect("top").join("shared-test");
        write(&file, "x");
        assert_eq!(w.run(Request::Trash(vec![file])).done(), 1);
        let entries = w.engine().trash(&[base.parent().expect("top").to_path_buf()]);
        let stored =
            &entries.iter().find(|e| e.original.ends_with("shared-test")).expect("e").stored;
        assert!(stored.to_string_lossy().contains(expected), "{}", stored.display());
        assert_eq!(w.run(Request::Restore(entries)).failed(), 0);
        fs::remove_file(base.parent().expect("top").join("shared-test")).expect("clean");
    };
    let own = format!("/.Trash-{}/", user());

    fs::create_dir(&base).expect("no sticky bit");
    trash_file(&own);
    fs::set_permissions(&base, PermissionsExt::from_mode(0o1777)).expect("sticky");
    trash_file(&format!("/.Trash/{}/", user()));
    fs::remove_dir_all(&base).expect("remove");

    let elsewhere = w.root.join("elsewhere");
    fs::create_dir(&elsewhere).expect("dir");
    fs::set_permissions(&elsewhere, PermissionsExt::from_mode(0o1777)).expect("sticky");
    symlink(&elsewhere, &base).expect("link");
    trash_file(&own);
    fs::remove_file(&base).expect("clean");
}

/// Scenario: Name already exists in trash
#[test]
fn name_already_exists_in_trash() {
    let w = World::new();
    for folder in ["1", "2"] {
        write(w.from.join(folder).join("same.txt"), folder);
        w.run(Request::Trash(vec![w.from.join(folder).join("same.txt")]));
    }
    let entries = w.trashed();
    assert_eq!(entries.len(), 2);
    assert_eq!(w.run(Request::Restore(entries)).done(), 2);
    assert_eq!(read(w.from.join("1/same.txt")), "1");
    assert_eq!(read(w.from.join("2/same.txt")), "2");
}

/// Scenario: Symbolic link
#[test]
fn symbolic_link() {
    if !has_links() {
        return;
    }
    let w = World::new();
    write(w.root.join("goal/file"), "x");
    link_folder(w.root.join("goal"), w.from.join("link")).expect("link");
    assert_eq!(w.run(Request::Trash(vec![w.from.join("link")])).done(), 1);
    assert!(gone(w.from.join("link")));
    assert_eq!(read(w.root.join("goal/file")), "x");
    assert_eq!(w.trashed()[0].kind, Kind::Link);
}

/// Scenario: No usable trash
/// Scenario: Drive without a Recycle Bin
#[test]
fn no_usable_trash() {
    let mut w = World::new();
    write(w.from.join("a"), "x");
    w.probe(|name, _| (name == "trash.find").then_some(EPERM));
    let report = w.run(Request::Trash(vec![w.from.join("a")]));
    assert_eq!(report.items[0].reason, Some(Reason::TrashUnavailable));
    assert_eq!(report.items[0].status, Status::Failed);
    assert_eq!(read(w.from.join("a")), "x");
}

#[test]
fn trash_on_another_disk_is_not_filled_by_copying() {
    let mut w = World::new();
    write(w.from.join("a"), "x");
    w.probe(|name, _| (name == "trash.rename").then_some(EXDEV));
    let report = w.run(Request::Trash(vec![w.from.join("a")]));
    assert_eq!(report.items[0].reason, Some(Reason::TrashUnavailable));
    assert_eq!(read(w.from.join("a")), "x");
    assert_eq!(infos_in(&w.config.home_trash).len(), 0);
}

/// Scenario: Original place is free
#[test]
fn original_place_is_free() {
    let w = World::new();
    build_tree(&w.from.join("tree"), 5);
    let before = snapshot(&w.from);
    w.run(Request::Trash(vec![w.from.join("tree")]));
    assert!(gone(w.from.join("tree")));
    assert_eq!(w.run(Request::Restore(w.trashed())).done(), 1);
    assert_eq!(snapshot(&w.from), before);
    assert_eq!(w.trashed().len(), 0);
    assert_eq!(infos_in(&w.config.home_trash).len(), 0);
}

/// Scenario: Original folder is gone
#[test]
fn original_folder_is_gone() {
    let w = World::new();
    write(w.from.join("deep/er/a"), "x");
    w.run(Request::Trash(vec![w.from.join("deep/er/a")]));
    fs::remove_dir_all(w.from.join("deep")).expect("remove");
    assert_eq!(w.run(Request::Restore(w.trashed())).done(), 1);
    assert_eq!(read(w.from.join("deep/er/a")), "x");
}

/// Scenario: Original place is taken
#[test]
fn original_place_is_taken() {
    let w = World::new();
    write(w.from.join("a"), "old");
    w.run(Request::Trash(vec![w.from.join("a")]));
    write(w.from.join("a"), "new");
    let mut asked = false;
    w.run_with(Request::Restore(w.trashed()), Options::default(), |q| {
        assert!(matches!(q, Question::Conflict { .. }));
        assert_eq!(read(w.from.join("a")), "new");
        asked = true;
        Answer::Skip
    });
    assert!(asked);
    assert_eq!(read(w.from.join("a")), "new");
    assert_eq!(read(&w.trashed()[0].stored), "old");
}

/// Scenario: Confirmation is missing
#[test]
fn confirmation_is_missing() {
    let w = World::new();
    write(w.from.join("a/b"), "x");
    let engine = w.engine();
    for confirmed_items in [None, Some(1), Some(3)] {
        let plan = engine.plan(Request::Delete(vec![w.from.join("a")])).expect("plan");
        assert_eq!(plan.item_count(), 2);
        assert!(!plan.kind().can_undo());
        let result = engine.start(plan, Options { confirmed_items, ..Options::default() });
        assert_eq!(result.err(), Some(Error::ConfirmationNeeded { expected: 2 }));
    }
    assert_eq!(read(w.from.join("a/b")), "x");
}

/// Scenario: Folder contains a link to another folder
#[test]
fn folder_contains_a_link_to_another_folder() {
    if !has_links() {
        return;
    }
    let w = World::new();
    write(w.root.join("outside/keep"), "x");
    write(w.from.join("a/deep/file"), "y");
    link_folder(w.root.join("outside"), w.from.join("a/deep/link")).expect("link");
    let options = Options { confirmed_items: Some(4), ..Options::default() };
    let report = w.run_with(Request::Delete(vec![w.from.join("a")]), options, |q| panic!("{q:?}"));
    assert_eq!(report.done(), 4, "{report:#?}");
    assert!(gone(w.from.join("a")));
    assert_eq!(read(w.root.join("outside/keep")), "x");
    assert!(!w.engine().history(1).expect("history")[0].can_undo);
}

/// Scenario: Content changed after confirmation
#[test]
fn content_changed_after_confirmation() {
    let w = World::new();
    write(w.from.join("a/b"), "x");
    let engine = w.engine();
    let plan = engine.plan(Request::Delete(vec![w.from.join("a")])).expect("plan");
    write(w.from.join("a/new"), "important");
    let options = Options { confirmed_items: Some(2), ..Options::default() };
    let report = engine.start(plan, options).expect("start").wait();
    let outdated = Error::ConfirmationOutdated { confirmed: 2, found: 3 };
    assert_eq!(report.outcome, Outcome::Stopped(outdated));
    assert_eq!(
        (read(w.from.join("a/b")), read(w.from.join("a/new"))),
        ("x".into(), "important".into())
    );
}
