//! Scenarios of the `file-transfer` specification. Each test names its scenario.
#![allow(missing_docs)]
mod common;

use std::ffi::OsStr;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt};
#[cfg(unix)]
use std::os::unix::net::UnixListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
#[cfg(unix)]
use std::time::SystemTime;

use common::*;
use ferro_core::{Answer, Error, Note, Options, Outcome, Question, Reason, Status};
#[cfg(unix)]
use rustix::fs::{XattrFlags, getxattr, setxattr};

fn overwrite() -> Options {
    Options { on_conflict: Some(Answer::Overwrite), ..Options::default() }
}

/// Scenario: Successful copy
#[test]
fn successful_copy() {
    let w = World::new();
    write(w.from.join("a.txt"), "hello");
    let report = w.run(w.copy(&["a.txt"]));
    assert_eq!((report.done(), report.outcome), (1, Outcome::Finished));
    assert_eq!(read(w.to.join("a.txt")), "hello");
    assert_eq!(read(w.from.join("a.txt")), "hello");
    no_temporary_files(&w.to);
}

#[test]
fn whole_tree_is_the_same() {
    let w = World::new();
    build_tree(&w.from.join("tree"), 7);
    let report = w.run(w.copy(&["tree"]));
    assert_eq!(report.done(), report.items.len(), "{report:#?}");
    assert_eq!(snapshot(&w.from), snapshot(&w.to));
}

/// Scenario: Copy is cancelled
#[test]
fn copy_is_cancelled() {
    let mut w = World::new();
    write(w.from.join("big"), bytes(1, 8 << 20));
    let (reached, at_chunk) = std::sync::mpsc::channel();
    let chunks = std::sync::atomic::AtomicUsize::new(0);
    w.probe(move |name, _| {
        if name == "copy.chunk" && chunks.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 4 {
            let _ = reached.send(());
            std::thread::sleep(Duration::from_millis(200));
        }
        None
    });
    let engine = w.engine();
    let job = engine.start(w.plan(w.copy(&["big"])), Options::default()).expect("start");
    at_chunk.recv().expect("chunk");
    job.cancel();
    let report = job.wait();
    assert_eq!((report.outcome, report.items[0].status), (Outcome::Cancelled, Status::Skipped));
    assert_eq!(walk(&w.to).len(), 0);
}

/// Scenario: Disk becomes full
#[test]
fn disk_becomes_full() {
    let mut w = World::new();
    write(w.from.join("a"), bytes(2, 3 << 20));
    w.probe(|name, _| (name == "copy.chunk").then_some(ENOSPC));
    let to = w.to.clone();
    let report = w.run_with(w.copy(&["a"]), Options::default(), |q| {
        assert!(matches!(q, Question::DiskFull(_)));
        assert_eq!(walk(&to).len(), 0, "the unfinished file must not keep the disk full");
        Answer::Skip
    });
    assert_eq!(report.items[0].reason, Some(Reason::Full));
    assert!(gone(w.to.join("a")));
    assert_eq!(fs::read(w.from.join("a")).expect("source"), bytes(2, 3 << 20));
}

/// Scenario: Name is already taken
#[test]
fn name_is_already_taken() {
    let w = World::new();
    write(w.from.join("a"), "new");
    write(w.to.join("a"), "old");
    let mut asked = 0;
    let report = w.run_with(w.copy(&["a"]), Options::default(), |q| {
        assert!(matches!(q, Question::Conflict { .. }));
        assert_eq!(read(w.to.join("a")), "old");
        asked += 1;
        Answer::Skip
    });
    assert_eq!((asked, report.skipped()), (1, 1));
}

/// Scenario: Skip
#[test]
fn skip() {
    let w = World::new();
    write(w.from.join("a"), "new");
    write(w.to.join("a"), "old");
    let report = w.run_with(w.copy(&["a"]), Options::default(), |_| Answer::Skip);
    assert_eq!(report.items[0].status, Status::Skipped);
    assert_eq!(report.items[0].reason, Some(Reason::Chosen));
    assert_eq!((read(w.from.join("a")), read(w.to.join("a"))), ("new".into(), "old".into()));
}

/// Scenario: Keep both
#[test]
fn keep_both() {
    let w = World::new();
    write(w.from.join("report.pdf"), "new");
    write(w.to.join("report.pdf"), "old");
    w.run_with(w.copy(&["report.pdf"]), Options::default(), |_| Answer::KeepBoth);
    assert_eq!(read(w.to.join("report.pdf")), "old");
    assert_eq!(read(w.to.join("report (2).pdf")), "new");
}

#[test]
fn keep_both_moves_a_folders_items_along() {
    let w = World::new();
    write(w.from.join("a/x"), "in folder");
    write(w.to.join("a"), "a file");
    w.run_with(w.copy(&["a"]), Options::default(), |_| Answer::KeepBoth);
    assert_eq!(read(w.to.join("a")), "a file");
    assert_eq!(read(w.to.join("a (2)/x")), "in folder");
}

/// Scenario: Another program creates the file first
#[test]
fn another_program_creates_the_file_first() {
    for request in ["copy", "move"] {
        let mut w = World::new();
        write(w.from.join("a"), "mine");
        let theirs = w.to.join("a");
        let create = once(move || write(&theirs, "theirs"));
        w.probe(move |name, _| {
            if name == "place.intended" {
                create();
            }
            None
        });
        let request = if request == "copy" { w.copy(&["a"]) } else { w.moving(&["a"]) };
        let mut asked = false;
        w.run_with(request, Options::default(), |q| {
            assert!(matches!(q, Question::Conflict { .. }));
            asked = true;
            Answer::Skip
        });
        assert!(asked);
        assert_eq!(
            (read(w.to.join("a")), read(w.from.join("a"))),
            ("theirs".into(), "mine".into())
        );
        no_temporary_files(&w.to);
    }
}

/// Scenario: Overwrite a file
#[test]
fn overwrite_a_file() {
    for moving in [false, true] {
        let w = World::new();
        write(w.from.join("a"), "new");
        write(w.to.join("a"), "old");
        let request = if moving { w.moving(&["a"]) } else { w.copy(&["a"]) };
        w.run_with(request, overwrite(), |q| panic!("{q:?}"));
        assert_eq!(read(w.to.join("a")), "new");
        assert_eq!(gone(w.from.join("a")), moving);
        let trashed = w.trashed();
        assert_eq!((trashed.len(), read(&trashed[0].stored)), (1, "old".into()));
        assert_eq!(trashed[0].original, w.to.join("a"));
    }
}

/// Scenario: Trash is not available
#[test]
fn trash_is_not_available() {
    for (answer, content) in [(Answer::Skip, "old"), (Answer::ReplacePermanently, "new")] {
        let mut w = World::new();
        write(w.from.join("a"), "new");
        write(w.to.join("a"), "old");
        w.probe(|name, _| (name == "trash.find").then_some(EPERM));
        let mut asked = false;
        w.run_with(w.copy(&["a"]), overwrite(), |q| {
            assert!(matches!(q, Question::TrashUnavailable(_)));
            assert_eq!(read(w.to.join("a")), "old");
            asked = true;
            answer
        });
        assert!(asked);
        assert_eq!(read(w.to.join("a")), content);
        no_temporary_files(&w.to);
    }
}

#[test]
fn old_file_returns_if_the_new_one_cannot_be_placed() {
    let mut w = World::new();
    write(w.from.join("a"), "new");
    write(w.to.join("a"), "old");
    w.probe(|name, _| (name == "place.intended").then_some(EPERM));
    let report = w.run_with(w.copy(&["a"]), overwrite(), |q| panic!("{q:?}"));
    assert_eq!(report.failed(), 1);
    assert_eq!(read(w.to.join("a")), "old");
    assert_eq!(w.trashed().len(), 0);
}

/// Scenario: Folder already exists
#[test]
fn folder_already_exists() {
    for moving in [false, true] {
        let w = World::new();
        write(w.from.join("a/one.txt"), "1");
        write(w.to.join("a/two.txt"), "2");
        w.run(if moving { w.moving(&["a"]) } else { w.copy(&["a"]) });
        assert_eq!(read(w.to.join("a/one.txt")), "1");
        assert_eq!(read(w.to.join("a/two.txt")), "2");
        assert_eq!(gone(w.from.join("a")), moving);
    }
}

#[test]
fn conflicts_inside_a_merged_folder_are_decided_for_each_file() {
    let w = World::new();
    for name in ["x", "y"] {
        write(w.from.join("a").join(name), "new");
        write(w.to.join("a").join(name), "old");
    }
    let plan = w.plan(w.copy(&["a"]));
    assert_eq!(plan.conflicts.len(), 2);
    w.run_with(w.copy(&["a"]), Options::default(), |q| match q {
        Question::Conflict { target, .. } if target.ends_with("x") => Answer::Overwrite,
        _ => Answer::Skip,
    });
    assert_eq!((read(w.to.join("a/x")), read(w.to.join("a/y"))), ("new".into(), "old".into()));
}

/// Scenario: File and folder share a name
#[test]
fn file_and_folder_share_a_name() {
    let w = World::new();
    write(w.from.join("a"), "file");
    write(w.to.join("a/inside"), "x");
    let mut asked = false;
    w.run_with(w.copy(&["a"]), Options::default(), |q| {
        asked = matches!(q, Question::Conflict { .. });
        Answer::Skip
    });
    assert!(asked);
    assert_eq!(read(w.to.join("a/inside")), "x");
}

/// Scenario: Same file system
#[test]
fn same_file_system() {
    let w = World::new();
    write(w.from.join("a"), "x");
    write(w.from.join("dir/b"), "y");
    let before = item_number(&w.from.join("dir/b"));
    let report = w.run(w.moving(&["a", "dir"]));
    assert_eq!(report.items.len(), 2, "a folder is renamed as one item");
    assert_eq!(item_number(&w.to.join("dir/b")), before);
    assert_eq!(walk(&w.from).len(), 0);
}

/// Scenario: Different file systems
#[test]
fn different_file_systems() {
    let Some(w) = World::two_disks() else { return };
    build_tree(&w.from.join("tree"), 3);
    let before = snapshot(&w.from);
    let report = w.run(w.moving(&["tree"]));
    assert_eq!(report.done(), report.items.len(), "{report:#?}");
    assert_eq!(snapshot(&w.to), before);
    assert_eq!(walk(&w.from).len(), 0);
}

#[test]
fn a_disk_border_that_the_plan_did_not_see_is_crossed_by_copying() {
    let mut w = World::new();
    write(w.from.join("a"), "x");
    let first = std::sync::atomic::AtomicBool::new(true);
    w.probe(move |name, _| {
        let hit =
            name == "rename.exclusive" && first.swap(false, std::sync::atomic::Ordering::SeqCst);
        hit.then_some(EXDEV)
    });
    assert_eq!(w.run(w.moving(&["a"])).done(), 1);
    assert_eq!(read(w.to.join("a")), "x");
    assert!(gone(w.from.join("a")));
}

/// Scenario: Checksum check is on
#[test]
fn checksum_check_is_on() {
    let Some(mut w) = World::two_disks() else { return };
    write(w.from.join("a"), bytes(4, 2 << 20));
    w.probe(|name, path| {
        if name == "temp.flushed" {
            let mut data = fs::read(path).expect("read");
            data[1_500_000] ^= 1;
            fs::write(path, data).expect("damage");
        }
        None
    });
    let report = w.run(w.moving(&["a"]));
    assert_eq!(report.items[0].reason, Some(Reason::Checksum));
    assert_eq!(report.failed(), 1);
    assert_eq!(walk(&w.to).len(), 0);
    assert_eq!(fs::read(w.from.join("a")).expect("source"), bytes(4, 2 << 20));
}

/// Scenario: Checksum check by default
#[test]
fn checksum_check_by_default() {
    for moving in [false, true] {
        let Some(mut w) = World::two_disks() else { return };
        write(w.from.join("a"), "right");
        w.probe(|name, path| {
            if name == "temp.flushed" {
                fs::write(path, "wrong").expect("damage");
            }
            None
        });
        let report = w.run(if moving { w.moving(&["a"]) } else { w.copy(&["a"]) });
        assert_eq!(report.failed(), usize::from(moving));
    }
}

/// Scenario: Move is cancelled between files
#[test]
fn move_is_cancelled_between_files() {
    let Some(mut w) = World::two_disks() else { return };
    for i in 0..20 {
        write(w.from.join(format!("dir/{i:02}")), bytes(i, 5000));
    }
    let (reached, half) = std::sync::mpsc::channel();
    w.probe(move |name, path| {
        if name == "remove.done" && path.ends_with("09") {
            let _ = reached.send(());
            std::thread::sleep(Duration::from_millis(200));
        }
        None
    });
    let engine = w.engine();
    let job = engine.start(w.plan(w.moving(&["dir"])), Options::default()).expect("start");
    half.recv().expect("half");
    job.cancel();
    assert_eq!(job.wait().outcome, Outcome::Cancelled);
    for i in 0..20 {
        let name = format!("dir/{i:02}");
        let found = fs::read(w.from.join(&name)).or_else(|_| fs::read(w.to.join(&name)));
        assert_eq!(found.expect("one complete file"), bytes(i, 5000));
    }
    assert!(!gone(w.from.join("dir/15")));
}

/// Scenario: Details are supported
#[cfg(unix)]
#[test]
fn details_are_supported() {
    let w = World::new();
    let source = w.from.join("a");
    write(&source, "x");
    fs::set_permissions(&source, PermissionsExt::from_mode(0o640)).expect("mode");
    let attribute = setxattr(&source, "user.colour", b"red", XattrFlags::empty());
    // Owner: rw, user 1: r, group: r, mask: r, others: none.
    let list = [
        2u8, 0, 0, 0, 1, 0, 6, 0, 255, 255, 255, 255, 2, 0, 4, 0, 1, 0, 0, 0, 4, 0, 4, 0, 255, 255,
        255, 255, 16, 0, 4, 0, 255, 255, 255, 255, 32, 0, 0, 0, 255, 255, 255, 255,
    ];
    let access = setxattr(&source, "system.posix_acl_access", &list, XattrFlags::empty());
    let old = SystemTime::UNIX_EPOCH + Duration::new(1_000_000_000, 123_456_789);
    fs::File::open(&source).expect("open").set_modified(old).expect("time");

    let report = w.run(w.copy(&["a"]));
    assert_eq!(report.items[0].notes, []);
    let copy = w.to.join("a");
    let meta = fs::metadata(&copy).expect("meta");
    assert_eq!(meta.mode() & 0o7777, 0o640);
    assert_eq!(meta.modified().expect("time"), old);
    let mut buffer = [0u8; 100];
    if attribute.is_ok() {
        let length = getxattr(&copy, "user.colour", &mut buffer[..]).expect("attribute");
        assert_eq!(&buffer[..length], b"red");
    }
    if access.is_ok() {
        let length = getxattr(&copy, "system.posix_acl_access", &mut buffer[..]).expect("list");
        assert_eq!(&buffer[..length], list);
    }
}

/// Scenario: Detail is not supported
#[cfg(unix)]
#[test]
fn detail_is_not_supported() {
    let mut w = World::new();
    write(w.from.join("a"), "x");
    if setxattr(w.from.join("a"), "user.colour", b"red", XattrFlags::empty()).is_err() {
        return;
    }
    w.probe(|name, _| (name == "details.attribute").then_some(ENOTSUP));
    let report = w.run(w.copy(&["a"]));
    assert_eq!(read(w.to.join("a")), "x");
    assert_eq!(report.items[0].status, Status::Done);
    assert_eq!(report.items[0].notes, [Note::Attributes(vec!["user.colour".into()])]);
}

/// Scenario: Sparse file
#[cfg(unix)]
#[test]
fn sparse_file() {
    for two_disks in [false, true] {
        let w = if two_disks { World::two_disks() } else { Some(World::new()) };
        let Some(w) = w else { return };
        let file = fs::File::create(w.from.join("a")).expect("create");
        file.set_len(64 << 20).expect("length");
        std::os::unix::fs::FileExt::write_all_at(&file, b"middle", 32 << 20).expect("write");
        w.run(w.copy(&["a"]));
        let meta = fs::metadata(w.to.join("a")).expect("meta");
        assert_eq!(meta.len(), 64 << 20);
        assert!(meta.blocks() * 512 < 1 << 20, "uses {} blocks", meta.blocks());
        assert!(fs::read(w.to.join("a")).expect("a") == fs::read(w.from.join("a")).expect("b"));
    }
}

/// Scenario: Owner cannot be kept
#[cfg(unix)]
#[test]
fn owner_cannot_be_kept() {
    let mut w = World::new();
    write(w.from.join("tool"), "x");
    // Only root can create a file of another owner. Others take a program of the system.
    let program = if rustix::process::geteuid().is_root() {
        std::os::unix::fs::chown(w.from.join("tool"), Some(1234), None).expect("owner");
        let set_id = PermissionsExt::from_mode(0o4755);
        fs::set_permissions(w.from.join("tool"), set_id).expect("mode");
        w.from.join("tool")
    } else {
        let program = std::path::PathBuf::from("/usr/bin/passwd");
        if !fs::metadata(&program).is_ok_and(|meta| meta.mode() & 0o4000 != 0) {
            return;
        }
        program
    };
    w.probe(|name, _| (name == "details.owner").then_some(EPERM));
    let name = program.file_name().expect("name").to_os_string();
    let target = w.to.clone();
    let report = w.run(ferro_core::Request::Copy { sources: vec![program], target });
    assert_eq!(fs::metadata(w.to.join(name)).expect("meta").mode() & 0o7777, 0o755);
    assert!(report.items[0].notes.contains(&Note::SetId));
}

/// Scenario: Link to a file outside the folder
#[test]
fn link_to_a_file_outside_the_folder() {
    if !has_links() {
        return;
    }
    let w = World::new();
    write(w.root.join("outside"), "secret");
    fs::create_dir(w.from.join("a")).expect("dir");
    link_file("../../outside", w.from.join("a/link")).expect("link");
    w.run(w.copy(&["a"]));
    assert_eq!(fs::read_link(w.to.join("a/link")).expect("link"), OsStr::new("../../outside"));
    assert_eq!(read(w.root.join("outside")), "secret");
}

/// Scenario: Broken link
#[test]
fn broken_link() {
    if !has_links() {
        return;
    }
    let w = World::new();
    link_file("/no/such/file", w.from.join("a")).expect("link");
    assert_eq!(w.run(w.copy(&["a"])).done(), 1);
    assert_eq!(fs::read_link(w.to.join("a")).expect("link"), OsStr::new("/no/such/file"));
}

/// Scenario: Folder is replaced by a link during the job
#[test]
fn folder_is_replaced_by_a_link_during_the_job() {
    if !has_links() {
        return;
    }
    for swap_source in [true, false] {
        for moving in [false, true] {
            let mut w = World::new();
            for name in ["dir/1", "dir/2", "dir/3"] {
                write(w.from.join(name), "inside");
                write(w.root.join("outside").join(name.trim_start_matches("dir/")), "outside");
            }
            if moving {
                fs::create_dir(w.to.join("dir")).expect("merge target");
            }
            let victim = if swap_source { w.from.join("dir") } else { w.to.join("dir") };
            let (outside, away) = (w.root.join("outside"), w.root.join("away"));
            let swapped = Arc::new(AtomicBool::new(false));
            let done = Arc::clone(&swapped);
            let swap = once(move || match fs::rename(&victim, &away) {
                Ok(()) => {
                    link_folder(&outside, &victim).expect("swap");
                    done.store(true, Ordering::SeqCst);
                }
                // Windows does not allow it while the job works in the folder.
                Err(_) if cfg!(windows) => {}
                Err(e) => panic!("{e}"),
            });
            w.probe(move |name, path| {
                if name == "place.done" && path.to_string_lossy().contains("dir") {
                    swap();
                }
                None
            });
            let before = snapshot(&w.root.join("outside"));
            let report = w.run_with(
                if moving { w.moving(&["dir"]) } else { w.copy(&["dir"]) },
                Options::default(),
                |q| panic!("{q:?}"),
            );
            let swapped = swapped.load(Ordering::SeqCst);
            assert_eq!(report.failed() >= 2, swapped, "{report:#?}");
            assert_eq!(snapshot(&w.root.join("outside")), before);
            for path in walk(&w.to) {
                if fs::symlink_metadata(&path).expect("meta").is_file() {
                    assert_eq!(read(path), "inside");
                }
            }
        }
    }
}

/// Scenario: Folder into its own subfolder
#[test]
fn folder_into_its_own_subfolder() {
    let w = World::new();
    fs::create_dir_all(w.from.join("a/b")).expect("dirs");
    for moving in [false, true] {
        let (sources, target) = (vec![w.from.join("a")], w.from.join("a/b"));
        let request = if moving {
            ferro_core::Request::Move { sources, target }
        } else {
            ferro_core::Request::Copy { sources, target }
        };
        assert!(matches!(w.engine().plan(request), Err(Error::IntoItself(_))));
    }
    assert_eq!(walk(&w.from).len(), 2);
}

/// Scenario: Same file through another path
#[test]
fn same_file_through_another_path() {
    if !has_links() {
        return;
    }
    let w = World::new();
    write(w.from.join("a"), "x");
    link_folder(&w.from, w.root.join("other")).expect("link");
    let sources = vec![w.from.join("a")];
    let request = ferro_core::Request::Copy { sources, target: w.root.join("other") };
    assert!(matches!(w.engine().plan(request), Err(Error::SameItem(_))));
    assert_eq!(read(w.from.join("a")), "x");
}

/// Scenario: Name is not valid UTF-8
#[test]
fn name_is_not_valid_utf8() {
    let w = World::new();
    let name = odd_name("odd", "name");
    if fs::write(w.from.join(&name), "x").is_err() {
        return; // exFAT cannot store it
    }
    let sources = vec![w.from.join(&name)];
    w.run(ferro_core::Request::Copy { sources, target: w.to.clone() });
    let found = fs::read_dir(&w.to).expect("dir").next().expect("one").expect("entry");
    assert_eq!(found.file_name(), name);
}

/// Scenario: Folder contains a named pipe
#[cfg(unix)]
#[test]
fn folder_contains_a_named_pipe() {
    let w = World::new();
    write(w.from.join("a/file"), "x");
    let pipe = w.from.join("a/pipe");
    rustix::fs::mknodat(
        rustix::fs::CWD,
        &pipe,
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::RWXU,
        0,
    )
    .expect("pipe");
    let _socket = UnixListener::bind(w.from.join("a/socket")).expect("socket");
    let report = w.run(w.copy(&["a"]));
    assert_eq!(read(w.to.join("a/file")), "x");
    let special: Vec<_> =
        report.items.iter().filter(|i| i.reason == Some(Reason::Special)).collect();
    assert_eq!((special.len(), special[0].status), (2, Status::Skipped));
    assert!(gone(w.to.join("a/pipe")));
}

/// Scenario: Another program writes to the source
#[test]
fn another_program_writes_to_the_source() {
    for answer in [Answer::Skip, Answer::Retry] {
        let mut w = World::new();
        write(w.from.join("a"), "before");
        let source = w.from.join("a");
        let change = once(move || write(&source, "after!"));
        w.probe(move |name, _| {
            if name == "temp.created" {
                std::thread::sleep(Duration::from_millis(20));
                change();
            }
            None
        });
        let report = w.run_with(w.copy(&["a"]), Options::default(), |q| {
            assert!(matches!(q, Question::SourceChanged(_)));
            answer
        });
        if answer == Answer::Retry {
            assert_eq!((report.done(), read(w.to.join("a"))), (1, "after!".into()));
        } else {
            assert_eq!(report.items[0].reason, Some(Reason::Changed));
            assert!(gone(w.to.join("a")));
        }
        no_temporary_files(&w.to);
    }
}

/// Scenario: No safe rename
#[test]
fn file_systems_without_exclusive_rename() {
    // First hard links are used, then an own empty file after a question.
    for links_too in [false, true] {
        let mut w = World::new();
        write(w.from.join("a"), "x");
        write(w.from.join("dir/b"), "y");
        w.probe(move |name, _| match name {
            "rename.exclusive" => Some(EINVAL),
            "rename.link" if links_too => Some(EPERM),
            _ => None,
        });
        let mut asked = 0;
        let mut answer = |q: &Question| {
            assert!(matches!(q, Question::NoSafeRename(_)));
            asked += 1;
            Answer::Proceed
        };
        let report = w.run_with(w.copy(&["a"]), Options::default(), &mut answer);
        assert_eq!(report.done(), 1);
        // Windows cannot replace an empty folder in one step, but its rename is always safe.
        if cfg!(unix) {
            let report = w.run_with(w.moving(&["dir"]), Options::default(), &mut answer);
            assert_eq!(report.done(), 1);
            assert_eq!(read(w.to.join("dir/b")), "y");
        }
        assert_eq!(asked, usize::from(links_too));
        assert_eq!(read(w.to.join("a")), "x");
        no_temporary_files(&w.to);

        // A taken name is still never replaced.
        write(w.from.join("a"), "newer");
        w.run_with(w.copy(&["a"]), Options::default(), |q| {
            assert!(matches!(q, Question::Conflict { .. }));
            Answer::Skip
        });
        assert_eq!(read(w.to.join("a")), "x");
    }
}

#[test]
fn hard_links_become_separate_files_and_are_reported() {
    let w = World::new();
    write(w.from.join("a"), "x");
    if fs::hard_link(w.from.join("a"), w.from.join("b")).is_err() {
        return;
    }
    let report = w.run(w.copy(&["a", "b"]));
    assert!(report.items.iter().all(|item| item.notes == [Note::HardLink]));
}

#[test]
fn a_folder_that_contains_the_source_is_never_overwritten() {
    let w = World::new();
    write(w.to.join("a/a"), "deep");
    let request =
        ferro_core::Request::Move { sources: vec![w.to.join("a/a")], target: w.to.clone() };
    let report = w.run_with(request, overwrite(), |q| panic!("{q:?}"));
    assert_eq!(report.failed(), 1);
    assert_eq!(read(w.to.join("a/a")), "deep");
}

/// Copy, conflicts, trash and undo with a USB stick as the target. See
/// `scripts/test-filesystems.sh`.
#[test]
fn fat_target() {
    let Some(base) = std::env::var_os("FERRO_TEST_FAT") else { return };
    let mut w = World::new();
    let disk = tempfile::tempdir_in(base).expect("disk");
    w.to = real_path(disk.path());
    w.other = Some(disk);
    write(w.from.join("dir/a.txt"), "new");
    write(w.from.join("dir/big"), bytes(1, 5 << 20));
    link_file("a.txt", w.from.join("dir/link")).expect("link");
    let report = w.run(w.copy(&["dir"]));
    let failed: Vec<_> = report.items.iter().filter(|i| i.status == Status::Failed).collect();
    assert_eq!(failed.len(), 1, "only the link: {report:#?}");
    assert!(failed[0].source.ends_with("link"));
    assert_eq!(read(w.to.join("dir/a.txt")), "new");
    no_temporary_files(&w.to);

    write(w.to.join("dir/a.txt"), "old");
    w.run_with(w.copy(&["dir"]), overwrite(), |q| panic!("{q:?}"));
    assert_eq!(read(w.to.join("dir/a.txt")), "new");
    assert!(w.trashed().iter().any(|entry| fs::read(&entry.stored).expect("stored") == b"old"));
    w.undo_last();
    assert_eq!(read(w.to.join("dir/a.txt")), "old");

    fs::remove_file(w.from.join("dir/link")).expect("remove");
    let report = w.run_with(w.moving(&["dir"]), overwrite(), |q| panic!("{q:?}"));
    assert_eq!(report.done(), report.items.len(), "{report:#?}");
    assert!(gone(w.from.join("dir")));
    assert!(fs::read(w.to.join("dir/big")).expect("big") == bytes(1, 5 << 20));
}
