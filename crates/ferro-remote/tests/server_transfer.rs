//! Tests for `openspec/changes/add-remote-connections/specs/server-transfer`.
#![allow(clippy::unwrap_used)]

mod common;

use std::ffi::OsStr;
use std::fs;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, SystemTime};

use common::{Server, set_mode, there as remote, user};
#[cfg(unix)]
use common::{run, succeeds, symlink, text};
use ferro_core::{Answer, Error, Event, Outcome, Question, Reason, Report, Status};
use ferro_remote::{Place, Transfer};

/// Waits for the end and gives the same answer to every question.
fn finish(transfer: &Transfer, answer: Option<Answer>) -> (Report, usize) {
    let mut questions = 0;
    loop {
        match transfer.event() {
            Event::Ended => return (transfer.report().unwrap(), questions),
            Event::Question(question) => {
                questions += 1;
                let answer = answer.unwrap_or_else(|| panic!("unexpected: {question:?}"));
                transfer.answer(answer, false);
            }
        }
    }
}

type Found = (Vec<u8>, Option<Vec<u8>>, u32, u64);

#[cfg(unix)]
fn mode_of(meta: &fs::Metadata) -> u32 {
    std::os::unix::fs::MetadataExt::mode(meta) & 0o777
}

#[cfg(windows)]
fn mode_of(_: &fs::Metadata) -> u32 {
    0
}

/// Every path with its content, permissions and time.
fn tree(root: &Path) -> Vec<Found> {
    let mut found = Vec::new();
    let mut open = vec![root.to_path_buf()];
    while let Some(path) = open.pop() {
        let meta = path.symlink_metadata().unwrap();
        let name = path.strip_prefix(root).unwrap().as_os_str().as_encoded_bytes().to_vec();
        if meta.is_dir() {
            open.extend(fs::read_dir(&path).unwrap().map(|entry| entry.unwrap().path()));
            found.push((name, None, mode_of(&meta), 0));
        } else {
            let time = meta.modified().unwrap().duration_since(SystemTime::UNIX_EPOCH).unwrap();
            found.push((name, Some(fs::read(&path).unwrap()), mode_of(&meta), time.as_secs()));
        }
    }
    found.sort();
    found
}

fn leftovers(folder: &Path) -> usize {
    let names = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name());
    names.filter(|name| name.as_encoded_bytes().starts_with(b".ferro-")).count()
}

/// Scenario: There and back
#[test]
fn there_and_back() {
    let server = Server::start();
    let folder = server.path("local/Trip");
    fs::create_dir_all(folder.join("empty")).unwrap();
    fs::create_dir(folder.join("private")).unwrap();
    set_mode(&folder.join("private"), 0o700);
    let big: Vec<u8> =
        (0..3_000_001u32).map(|n| (n.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_234_567_890);
    for (name, content, mode) in [
        (OsStr::new("big.bin"), big.as_slice(), 0o600),
        (OsStr::new("private/run.sh"), b"#!/bin/sh\n".as_slice(), 0o750),
        (OsStr::new("nothing"), b"", 0o644),
        #[cfg(unix)]
        (OsStr::new("Zdj\u{119}cie & 'more'\n.txt"), b"x", 0o644),
        #[cfg(unix)]
        (OsStr::from_bytes(b"bad\xff.txt"), b"y", 0o644),
        #[cfg(windows)]
        (OsStr::new("Picture & 'more'.txt"), b"x", 0o644),
        #[cfg(windows)]
        (OsStr::new("100% [a].txt"), b"y", 0o644),
    ] {
        let path = folder.join(name);
        fs::write(&path, content).unwrap();
        fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
        set_mode(&path, mode);
    }
    let connection = server.open();
    let there = Place::on(&connection, connection.home());
    let here = Place::local(server.path("local"));
    let up = Transfer::start(&here, vec![folder.clone()], &there, None).unwrap();
    let (report, _) = finish(&up, None);
    assert_eq!((report.done(), &report.outcome), (8, &Outcome::Finished));
    assert_eq!(tree(&server.path("home/Trip")), tree(&folder));
    let names = connection.list_folder(&server.there("home/Trip")).unwrap();
    #[cfg(unix)]
    assert!(names.iter().any(|item| item.name.as_bytes() == b"bad\xff.txt"));
    #[cfg(windows)]
    {
        assert!(names.iter().any(|item| item.name == "100% [a].txt"));
        // Windows has no such permissions, so the server gets the usual ones.
        let modes = [("big.bin", 0o644), ("private", 0o755), ("private/run.sh", 0o644)];
        for (name, mode) in modes {
            assert_eq!(
                common::server_mode(&server.path("home/Trip").join(name), mode),
                mode,
                "{name}"
            );
        }
    }

    fs::create_dir(server.path("local/back")).unwrap();
    let back = Place::local(server.path("local/back"));
    let down = Transfer::start(&there, vec![server.there("home/Trip")], &back, None).unwrap();
    assert_eq!(finish(&down, None).0.done(), 8);
    assert_eq!(tree(&server.path("local/back/Trip")), tree(&folder));
    let progress = down.progress();
    assert_eq!((progress.items_done, progress.bytes_done), (8, progress.bytes_total));
    assert_eq!(leftovers(&server.path("home")) + leftovers(&server.path("local/back")), 0);

    let same = Transfer::start(&there, vec![server.there("home/Trip")], &there, None);
    assert!(matches!(same, Err(Error::SameItem(_))));
    let inside = Place::on(&connection, server.there("home/Trip/empty"));
    let inside = Transfer::start(&there, vec![server.there("home/Trip")], &inside, None);
    assert!(matches!(inside, Err(Error::IntoItself(_))));
}

/// Scenario: Links and special files
#[test]
fn links_and_special_files() {
    let server = Server::start();
    let folder = server.path("local/mix");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("file"), "x").unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("keep"), "keep").unwrap();
    let link = folder.join("link");
    #[cfg(unix)]
    {
        symlink(outside.path(), &link).unwrap();
        run("mkfifo", &[&text(&folder.join("pipe"))]);
    }
    // Windows has no special files in folders, and may need a right for links.
    #[cfg(windows)]
    if std::os::windows::fs::symlink_dir(outside.path(), &link).is_err() || !link.is_symlink() {
        return eprintln!("left out: links cannot be made here");
    }
    let connection = server.open();
    let there = Place::on(&connection, connection.home());
    let here = Place::local(server.path("local"));
    let up = Transfer::start(&here, vec![folder.clone()], &there, None).unwrap();
    let (report, _) = finish(&up, None);
    assert_eq!((report.done(), report.failed()), (2, if cfg!(unix) { 2 } else { 1 }));
    assert_eq!(fs::read_dir(server.path("home/mix")).unwrap().count(), 1);
    // Only the link is removed, and not what it leads to.
    let removal = ferro_remote::Removal::plan(&here, &[folder]).unwrap().start();
    assert_eq!(finish(&removal, None).0.failed(), 0);
    assert!(!server.path("local/mix").exists());
    assert_eq!(fs::read(outside.path().join("keep")).unwrap(), b"keep");
}

/// Scenario: Name is in use on the server
#[test]
fn name_in_use() {
    let server = Server::start();
    let connection = server.open();
    let there = Place::on(&connection, connection.home());
    let here = Place::local(server.path("local"));
    let (new, old) = (server.path("local/a.txt"), server.path("home/a.txt"));
    fs::write(&new, "new").unwrap();
    fs::write(&old, "old").unwrap();
    let copy = |answer| {
        let transfer = Transfer::start(&here, vec![new.clone()], &there, None).unwrap();
        let (report, questions) = finish(&transfer, Some(answer));
        assert_eq!(questions, 1);
        report
    };
    assert_eq!(copy(Answer::Skip).items[0].reason, Some(Reason::Chosen));
    assert_eq!(fs::read(&old).unwrap(), b"old");
    assert_eq!(copy(Answer::KeepBoth).items[0].target, Some(server.there("home/a (2).txt")));
    assert_eq!(fs::read(&old).unwrap(), b"old");
    assert_eq!(copy(Answer::ReplacePermanently).done(), 1);
    assert_eq!(fs::read(&old).unwrap(), b"new");
    assert_eq!(fs::read_dir(server.path("home")).unwrap().count(), 2);

    // An answer that was given before the start needs no question.
    let always = Some(Answer::KeepBoth);
    let transfer = Transfer::start(&here, vec![new.clone()], &there, always).unwrap();
    assert_eq!(finish(&transfer, None).0.items[0].target, Some(server.there("home/a (3).txt")));

    // A file never replaces a folder.
    fs::remove_file(&old).unwrap();
    fs::create_dir(&old).unwrap();
    fs::write(old.join("inside"), "x").unwrap();
    assert_eq!(copy(Answer::ReplacePermanently).skipped(), 1);
    assert!(old.join("inside").exists());
}

/// Scenario: Name appears during the copy
#[test]
fn name_appears() {
    let server = Server::start();
    let connection = server.open();
    let there = Place::on(&connection, connection.home());
    let source = server.path("local/big");
    fs::write(&source, vec![1; 60_000_000]).unwrap();
    let transfer =
        Transfer::start(&Place::local(server.path("local")), vec![source], &there, None).unwrap();
    while leftovers(&server.path("home")) == 0 {
        std::thread::sleep(Duration::from_millis(1));
    }
    fs::write(server.path("home/big"), "other").unwrap();
    let Event::Question(Question::Conflict { target, .. }) = transfer.event() else {
        panic!("no question")
    };
    assert_eq!(target, server.there("home/big"));
    let target = server.path("home/big");
    assert_eq!(fs::read(&target).unwrap(), b"other");
    transfer.answer(Answer::KeepBoth, false);
    assert_eq!(finish(&transfer, None).0.done(), 1);
    assert_eq!(fs::read(&target).unwrap(), b"other");
    assert_eq!(fs::metadata(server.path("home/big (2)")).unwrap().len(), 60_000_000);
}

/// Scenario: Cancel a transfer
#[test]
fn cancel() {
    let server = Server::start();
    let connection = server.open();
    let there = Place::on(&connection, connection.home());
    let here = Place::local(server.path("local"));
    fs::write(server.path("local/a"), "small").unwrap();
    fs::write(server.path("local/b"), vec![1; 200_000_000]).unwrap();
    let sources = vec![server.path("local/a"), server.path("local/b")];
    let transfer = Transfer::start(&here, sources, &there, None).unwrap();
    while transfer.progress().bytes_done < 1_000_000 {
        std::thread::sleep(Duration::from_millis(1));
    }
    transfer.pause();
    std::thread::sleep(Duration::from_millis(300));
    let paused = transfer.progress().bytes_done;
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(transfer.progress().bytes_done, paused);
    transfer.cancel();
    let (report, _) = finish(&transfer, None);
    assert_eq!((report.outcome, report.items[0].status), (Outcome::Cancelled, Status::Done));
    let names: Vec<_> =
        fs::read_dir(server.path("home")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, ["a"]);
}

/// Scenario: Connection is lost
#[test]
fn connection_lost() {
    let mut server = Server::start();
    let connection = server.open();
    let there = Place::on(&connection, connection.home());
    let here = Place::local(server.path("local"));
    for name in ["a", "b"] {
        fs::write(server.path("local").join(name), vec![1; 200_000_000]).unwrap();
    }
    fs::write(server.path("home/down"), vec![2; 200_000_000]).unwrap();
    let sources = vec![server.path("local/a"), server.path("local/b")];
    let up = Transfer::start(&here, sources, &there, None).unwrap();
    let other = server.open();
    let from = Place::on(&other, other.home());
    fs::create_dir(server.path("local/in")).unwrap();
    let into = Place::local(server.path("local/in"));
    let down = Transfer::start(&from, vec![server.there("home/down")], &into, None).unwrap();
    while up.progress().bytes_done < 1_000_000 || down.progress().bytes_done < 1_000_000 {
        std::thread::sleep(Duration::from_millis(1));
    }
    server.stop();
    assert_eq!(finish(&up, None).0.failed(), 2);
    assert_eq!(finish(&down, None).0.failed(), 1);
    assert!(connection.is_lost() && other.is_lost());
    assert!(!server.path("home/a").exists() && !server.path("home/b").exists());
    assert_eq!(fs::read_dir(server.path("local/in")).unwrap().count(), 0);
}

/// Scenario: Target disk is full
#[cfg(unix)] // The tests have no way to make a small disk on Windows.
#[test]
fn disk_full() {
    // This needs a small disk and the right to mount it.
    let server = Server::start();
    let disk = server.path("home/disk");
    fs::create_dir(&disk).unwrap();
    let mounted = succeeds("mount", &["-t", "tmpfs", "-o", "size=1m", "none", &text(&disk)]);
    if !mounted {
        eprintln!("skipped: mounting needs root");
        return;
    }
    fs::write(server.path("local/big"), vec![1; 5_000_000]).unwrap();
    let connection = server.open();
    let here = Place::local(server.path("local"));
    let up = Transfer::start(
        &here,
        vec![server.path("local/big")],
        &Place::on(&connection, remote(&disk)),
        None,
    );
    let (up, _) = finish(&up.unwrap(), None);
    fs::rename(server.path("local/big"), server.path("home/big")).unwrap();
    let there = Place::on(&connection, connection.home());
    let down = Transfer::start(&there, vec![server.there("home/big")], &Place::local(&disk), None);
    let (down, _) = finish(&down.unwrap(), None);
    let left = fs::read_dir(&disk).unwrap().count();
    run("umount", &[&text(&disk)]);
    assert_eq!((up.failed(), down.failed(), left), (1, 1, 0));
    assert_eq!(down.items[0].reason, Some(Reason::Full));
}

/// Scenario: No permission on the server
#[test]
fn no_permission() {
    let server = Server::start();
    fs::write(server.path("local/a"), "x").unwrap();
    let connection = server.open();
    let here = Place::local(server.path("local"));
    // Nobody can create files here, not even root.
    let there = Place::on(&connection, "/proc/self");
    let up = Transfer::start(&here, vec![server.path("local/a")], &there, None).unwrap();
    let (report, _) = finish(&up, None);
    assert_eq!(report.failed(), 1);
    let reason = report.items[0].reason.clone().unwrap();
    assert!(matches!(reason, Reason::Permission | Reason::NotFound), "{reason:?}");
}

#[test]
#[ignore = "run by killed, which stops it"]
fn killed_child() {
    let port = std::env::var("FERRO_TEST_PORT").unwrap().parse().unwrap();
    let root = std::path::PathBuf::from(std::env::var("FERRO_TEST_ROOT").unwrap());
    let user = user();
    let profile = ferro_remote::Profile {
        name: "x".into(),
        host: "127.0.0.1".into(),
        port,
        user,
        folder: String::new(),
        login: ferro_remote::Login::Key(root.join("ssh/id_test")),
    };
    let connection = ferro_remote::connect(&profile, &root.join("ssh")).unwrap().login("").unwrap();
    let there = Place::on(&connection, remote(&root.join("home")));
    let here = Place::local(root.join("local"));
    let transfer = Transfer::start(&here, vec![root.join("local/many")], &there, None).unwrap();
    println!("started");
    finish(&transfer, Some(Answer::ReplacePermanently));
}

/// Scenario: Ferro is killed during a transfer
#[test]
fn killed() {
    let server = Server::start();
    drop(server.open());
    let many = server.path("local/many");
    fs::create_dir(&many).unwrap();
    for number in 0..150 {
        fs::write(many.join(number.to_string()), vec![1; 100_000]).unwrap();
    }
    let there = server.path("home/many");
    let mut stopped = 0;
    for round in 0..15u64 {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "killed_child", "--ignored"])
            .env("FERRO_TEST_PORT", server.port.to_string())
            .env("FERRO_TEST_ROOT", server.dir.path())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        while child.try_wait().unwrap().is_none() && leftovers_or_none(&there) == 0 {
            std::thread::yield_now();
        }
        std::thread::sleep(Duration::from_millis(round * 9));
        stopped += usize::from(child.try_wait().unwrap().is_none());
        child.kill().unwrap();
        child.wait().unwrap();
        // The server may still work on the last requests.
        std::thread::sleep(Duration::from_millis(50));
        for entry in fs::read_dir(&there).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().as_encoded_bytes();
            if name.starts_with(b".ferro-") {
                // An old file that was put aside is complete too.
                if name.ends_with(b".old") {
                    assert_eq!(fs::metadata(&path).unwrap().len(), 100_000);
                }
                fs::remove_file(path).unwrap();
            } else {
                assert_eq!(fs::read(&path).unwrap(), vec![1; 100_000], "{path:?}");
            }
        }
    }
    assert!(stopped >= 5, "only {stopped} rounds were stopped in time");
}

fn leftovers_or_none(folder: &Path) -> usize {
    if folder.exists() { leftovers(folder) } else { 0 }
}
