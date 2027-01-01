//! Tests for `openspec/changes/add-server-move-delete`.
#![allow(clippy::unwrap_used)]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use common::{
    HAS_LINKS, Server, has_linux_server, number, run, set_mode, succeeds, symlink, text,
    there as remote, user,
};
use ferro_core::{Answer, Event, Outcome, Phase, Reason, Report, Status};
use ferro_remote::{Connection, Login, Place, Profile, Removal, Transfer, connect};

/// Waits for the end and gives the same answer to every question.
fn finish(transfer: &Transfer, answer: Option<Answer>) -> Report {
    loop {
        match transfer.event() {
            Event::Ended => return transfer.report().unwrap(),
            Event::Question(question) => {
                let answer = answer.unwrap_or_else(|| panic!("unexpected: {question:?}"));
                transfer.answer(answer, false);
            }
        }
    }
}

/// Content that stays readable when a test fails.
#[derive(Clone, PartialEq)]
struct Content(Vec<u8>);

impl std::fmt::Debug for Content {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let start = String::from_utf8_lossy(&self.0[..self.0.len().min(8)]);
        write!(f, "{} bytes {start:?}", self.0.len())
    }
}

/// Every path below a folder, with the content of files.
fn tree(root: &Path) -> BTreeMap<PathBuf, Option<Content>> {
    let mut found = BTreeMap::new();
    let mut open = vec![root.to_path_buf()];
    while let Some(path) = open.pop() {
        for entry in fs::read_dir(&path).unwrap() {
            let path = entry.unwrap().path();
            let content = path.is_file().then(|| Content(fs::read(&path).unwrap()));
            if path.is_dir() && !path.is_symlink() {
                open.push(path.clone());
            }
            found.insert(path.strip_prefix(root).unwrap().to_path_buf(), content);
        }
    }
    found
}

/// `trip` with a file of some blocks, an empty folder and a folder with a file.
fn make_trip(folder: &Path) -> PathBuf {
    let trip = folder.join("trip");
    fs::create_dir_all(trip.join("day 1")).unwrap();
    fs::create_dir(trip.join("empty")).unwrap();
    fs::write(trip.join("big"), vec![7; 900_000]).unwrap();
    fs::write(trip.join("day 1/note"), "hello").unwrap();
    trip
}

/// The connection, a folder here and the home folder there.
fn places(server: &Server) -> (Arc<Connection>, Place, Place) {
    let connection = server.open();
    let there = Place::on(&connection, server.there("home"));
    (connection, Place::local(server.path("local")), there)
}

fn start(from: &Place, source: PathBuf, to: &Place) -> Transfer {
    Transfer::start_move(from, vec![source], to, None).unwrap()
}

/// Scenario: Move to a server and back
#[test]
fn there_and_back() {
    let server = Server::start();
    let (_connection, here, there) = places(&server);
    let home = server.path("home");
    let trip = make_trip(&here.path);
    let before = tree(&here.path);
    let report = finish(&start(&here, trip, &there), None);
    assert_eq!((report.done(), report.items.len()), (5, 5), "{report:?}");
    assert_eq!((tree(&here.path), tree(&home)), (BTreeMap::new(), before.clone()));
    let report = finish(&start(&there, there.path.join("trip"), &here), None);
    assert_eq!(report.done(), 5, "{report:?}");
    assert_eq!((tree(&here.path), tree(&home)), (before, BTreeMap::new()));
}

/// Scenario: Move on the same server
#[test]
fn on_server() {
    let server = Server::start();
    let (_connection, _, there) = places(&server);
    let home = server.path("home");
    let trip = make_trip(&home);
    if HAS_LINKS {
        symlink("/nowhere", trip.join("link")).unwrap();
    }
    let before = number(&trip.join("big"));
    let other = there.with_path(there.path.join("other"));
    let other_folder = home.join("other");
    fs::create_dir(&other_folder).unwrap();
    let report = finish(&start(&there, remote(&trip), &other), None);
    assert_eq!((report.done(), report.items.len()), (1, 1));
    // The same file, so nothing was copied.
    assert_eq!(number(&other_folder.join("trip/big")), before);
    assert!(!trip.exists());

    // A folder with this name is there already: the content is merged.
    fs::create_dir(&trip).unwrap();
    fs::write(trip.join("big"), "small").unwrap();
    let report = finish(&start(&other, other.path.join("trip"), &there), Some(Answer::KeepBoth));
    assert_eq!((report.failed(), report.skipped()), (0, 0), "{report:?}");
    assert_eq!(tree(&other_folder), BTreeMap::new());
    let found = tree(&trip);
    assert_eq!(found[Path::new("big")], Some(Content(b"small".to_vec())));
    assert_eq!(found[Path::new("big (2)")], Some(Content(vec![7; 900_000])));
    assert_eq!(number(&trip.join("big (2)")), before);
    assert_eq!(trip.join("link").is_symlink(), HAS_LINKS);
    assert_eq!(found.len(), if HAS_LINKS { 6 } else { 5 });
}

/// The number of the disk that a folder is on.
fn disk_of(folder: &Path) -> String {
    run("stat", &["-c", "%d", &text(folder)])
}

/// Scenario: Move to another disk of the server
#[test]
fn other_disk() {
    let server = Server::start();
    let (_connection, _, there) = places(&server);
    let home = server.path("home");
    let disk = match tempfile::tempdir_in("/dev/shm") {
        Ok(disk) if disk_of(disk.path()) != disk_of(&home) => disk,
        _ => return eprintln!("left out: there is no second file system"),
    };
    let trip = make_trip(&home);
    let before = tree(&home);
    let report = finish(&start(&there, remote(&trip), &there.with_path(remote(disk.path()))), None);
    assert_eq!(report.done(), 5, "{report:?}");
    assert_eq!((tree(&home), tree(disk.path())), (BTreeMap::new(), before));
}

/// Scenario: Name is in use where an item moves to
#[test]
fn name_in_use() {
    let server = Server::start();
    let (_connection, here, there) = places(&server);
    let home = server.path("home");
    for same_machine in [false, true] {
        let from = if same_machine { there.with_path(server.there("from")) } else { here.clone() };
        let folder = server.path(if same_machine { "from" } else { "local" });
        for (answer, expected, stays) in [
            (Answer::Skip, "old", true),
            (Answer::ReplacePermanently, "new", false),
            (Answer::KeepBoth, "old", false),
        ] {
            for folder in [&folder, &home] {
                let _ = fs::remove_dir_all(folder);
                fs::create_dir_all(folder.join("trip")).unwrap();
            }
            fs::write(folder.join("trip/a"), "new").unwrap();
            fs::write(home.join("trip/a"), "old").unwrap();
            let report = finish(&start(&from, from.path.join("trip"), &there), Some(answer));
            assert_eq!(report.failed(), 0);
            assert_eq!(folder.join("trip/a").exists(), stays);
            // A folder that still has something in it stays as well.
            assert_eq!(folder.join("trip").exists(), stays);
            let found = tree(&home.join("trip"));
            assert_eq!(found[Path::new("a")], Some(Content(expected.into())));
            assert_eq!(found.len(), if answer == Answer::KeepBoth { 2 } else { 1 });
        }
    }
}

/// Scenario: Source and target are the same item
#[test]
fn onto_itself() {
    let server = Server::start();
    let (_connection, _, there) = places(&server);
    let home = server.path("home");
    // The server is this computer, and Ferro cannot know that.
    let here = Place::local(&home);
    let trip = make_trip(&home);
    let file = home.join("file");
    fs::write(&file, "x").unwrap();
    let before = tree(&home);
    for (from, to) in [(&here, &there), (&there, &here)] {
        for source in [&file, &trip] {
            let source = if from.is_local() { source.clone() } else { remote(source) };
            let move_it = start(from, source, to);
            let report = finish(&move_it, Some(Answer::ReplacePermanently));
            assert_eq!(tree(&home), before, "{report:?}");
            assert!(report.failed() > 0);
        }
    }
    // Two paths to one folder on the same connection.
    if !HAS_LINKS {
        return eprintln!("left out: there are no links");
    }
    symlink(&home, server.path("link")).unwrap();
    let link = there.with_path(server.there("link"));
    for source in [file, trip] {
        let report =
            finish(&start(&there, remote(&source), &link), Some(Answer::ReplacePermanently));
        let after = tree(&home);
        assert_eq!(after, before, "{report:?}");
    }
}

/// Scenario: Original cannot be removed
#[test]
fn protected_original() {
    let server = Server::start();
    let (_connection, here, there) = places(&server);
    let home = server.path("home");
    let trip = make_trip(&here.path);
    let before = tree(&here.path);
    if !protect(&trip, true) {
        return eprintln!("left out: this file system cannot protect a folder from root");
    }
    let report = finish(&start(&here, trip.clone(), &there), None);
    protect(&trip, false);
    let big = report.items.iter().find(|item| item.source == trip.join("big")).unwrap();
    assert_eq!(big.status, Status::Failed);
    assert!(big.reason.as_ref().unwrap().to_string().contains("the original stays"));
    assert!(trip.join("big").exists() && home.join("trip/big").exists());
    // What could move did move, and nothing is lost.
    for name in before.keys() {
        assert!(here.path.join(name).exists() || home.join(name).exists());
    }
}

/// Permissions do not stop root, but a mark does.
fn protect(folder: &Path, on: bool) -> bool {
    if !has_linux_server() {
        return false;
    }
    if user() == "root" {
        return succeeds("chattr", &[if on { "+i" } else { "-i" }, &text(folder)]);
    }
    set_mode(folder, if on { 0o555 } else { 0o755 });
    true
}

/// Scenario: Cancel a move
#[test]
fn cancel() {
    let server = Server::start();
    let (_connection, here, there) = places(&server);
    let home = server.path("home");
    let many = here.path.join("many");
    fs::create_dir(&many).unwrap();
    for number in 0..40 {
        fs::write(many.join(format!("{number:02}")), vec![number; 300_000]).unwrap();
    }
    let transfer = start(&here, many.clone(), &there);
    while transfer.progress().items_done < 5 {
        std::thread::yield_now();
    }
    transfer.cancel();
    let report = finish(&transfer, None);
    assert_eq!(
        (report.outcome.clone(), transfer.progress().phase),
        (Outcome::Cancelled, Phase::Ended)
    );
    let (left, moved) = (tree(&many), tree(&home.join("many")));
    assert!(!left.is_empty() && !moved.is_empty());
    assert_eq!(left.len() + moved.len(), 40, "every file is in one place");
}

#[test]
#[ignore = "run by killed, which stops it"]
fn killed_child() {
    let root = PathBuf::from(std::env::var("FERRO_TEST_ROOT").unwrap());
    let profile = Profile {
        name: "x".into(),
        host: "127.0.0.1".into(),
        port: std::env::var("FERRO_TEST_PORT").unwrap().parse().unwrap(),
        user: user(),
        folder: String::new(),
        login: Login::Key(root.join("ssh/id_test")),
    };
    let connection = connect(&profile, &root.join("ssh")).unwrap().login("").unwrap();
    let (here, there) =
        (Place::local(root.join("local")), Place::on(&connection, remote(&root.join("home"))));
    let back = std::env::var_os("FERRO_TEST_BACK").is_some();
    let (from, to) = if back { (there, here) } else { (here, there) };
    let transfer = Transfer::start_move(&from, vec![from.path.join("many")], &to, None).unwrap();
    finish(&transfer, Some(Answer::ReplacePermanently));
}

/// Scenario: Ferro is killed during a move
#[test]
fn killed() {
    let server = Server::start();
    let _connection = server.open();
    let content = |number: usize| vec![number as u8; 120_000];
    let mut stopped = 0;
    for round in 0..16 {
        let (from, to) = match round % 2 {
            0 => (server.path("local"), server.path("home")),
            _ => (server.path("home"), server.path("local")),
        };
        for folder in [&from, &to] {
            let _ = fs::remove_dir_all(folder.join("many"));
        }
        fs::create_dir(from.join("many")).unwrap();
        for number in 0..30 {
            fs::write(from.join(format!("many/{number}")), content(number)).unwrap();
        }
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args(["--exact", "killed_child", "--ignored"]).stdout(Stdio::null());
        command.env("FERRO_TEST_PORT", server.port.to_string());
        command.env("FERRO_TEST_ROOT", server.dir.path());
        if round % 2 == 1 {
            command.env("FERRO_TEST_BACK", "1");
        }
        let mut child = command.spawn().unwrap();
        while child.try_wait().unwrap().is_none() && !to.join("many").exists() {
            std::thread::yield_now();
        }
        std::thread::sleep(Duration::from_millis(round * 5));
        stopped += usize::from(child.try_wait().unwrap().is_none());
        child.kill().unwrap();
        child.wait().unwrap();
        // The server may still work on the last requests.
        std::thread::sleep(Duration::from_millis(50));
        // A file can have the name that it gets while it is put aside.
        let all: Vec<_> = [&from, &to]
            .into_iter()
            .filter(|folder| folder.join("many").exists())
            .flat_map(|folder| tree(&folder.join("many")))
            .collect();
        for number in 0..30 {
            let is_whole = all.iter().any(|(_, found)| *found == Some(Content(content(number))));
            assert!(is_whole, "file {number} is lost in round {round}");
        }
        for (name, found) in all {
            if !name.to_str().unwrap().starts_with(".ferro-") {
                let number = name.to_str().unwrap().parse().unwrap();
                assert_eq!(found, Some(Content(content(number))), "half a file has a final name");
            }
        }
    }
    assert!(stopped >= 5, "only {stopped} moves were stopped in time");
}

/// Scenario: Delete on a server
/// Scenario: Links are not followed
#[test]
fn delete() {
    let server = Server::start();
    let (connection, _, there) = places(&server);
    let home = server.path("home");
    let trip = make_trip(&home);
    fs::create_dir(server.path("outside")).unwrap();
    fs::write(server.path("outside/keep"), "keep").unwrap();
    if HAS_LINKS {
        symlink(server.path("outside"), trip.join("link")).unwrap();
        symlink(server.path("outside"), home.join("top")).unwrap();
        run("mkfifo", &[&text(&trip.join("pipe"))]);
    } else {
        for name in ["trip/link", "trip/pipe", "top"] {
            fs::write(home.join(name), "x").unwrap();
        }
    }
    fs::write(home.join("other"), "x").unwrap();
    let removal = Removal::plan(&there, &[remote(&trip), there.path.join("top")]).unwrap();
    assert_eq!(removal.item_count(), 8);
    assert!(removal.is_folder(&remote(&trip)) && !removal.is_folder(&there.path.join("top")));
    assert_eq!(tree(&home).len(), 9, "planning changes nothing");
    let report = finish(&removal.start(), None);
    assert_eq!((report.done(), report.outcome), (8, Outcome::Finished));
    assert_eq!(tree(&home).len(), 1);
    assert_eq!(fs::read(server.path("outside/keep")).unwrap(), b"keep");
    assert!(Removal::plan(&there, &[remote(&trip)]).is_err());
    connection.close();
    assert!(Removal::plan(&there, &[there.path.join("other")]).is_err());
}

/// Scenario: Something new appears after the question
/// Scenario: Item cannot be deleted
#[test]
fn delete_partly() {
    let server = Server::start();
    let (_connection, _, there) = places(&server);
    let home = server.path("home");
    let trip = make_trip(&home);
    let removal = Removal::plan(&there, &[remote(&trip)]).unwrap();
    fs::write(trip.join("day 1/new"), "new").unwrap();
    let report = finish(&removal.start(), None);
    assert_eq!((report.done(), report.skipped(), report.failed()), (3, 2, 0), "{report:?}");
    let left: Vec<_> = tree(&trip).into_keys().collect();
    assert_eq!(left, [PathBuf::from("day 1"), "day 1/new".into()]);

    if !protect(&trip.join("day 1"), true) {
        return eprintln!("left out: this file system cannot protect a folder from root");
    }
    let report = finish(&Removal::plan(&there, &[remote(&trip)]).unwrap().start(), None);
    protect(&trip.join("day 1"), false);
    assert_eq!((report.done(), report.skipped(), report.failed()), (0, 2, 1));
    let failed = report.items.iter().find(|item| item.status == Status::Failed).unwrap();
    assert_eq!(
        (&failed.source, &failed.reason),
        (&remote(&trip).join("day 1/new"), &Some(Reason::Permission))
    );
}

/// Scenario: Cancel a delete
#[test]
fn cancel_delete() {
    let server = Server::start();
    let (_connection, _, there) = places(&server);
    let home = server.path("home");
    let many = home.join("many");
    fs::create_dir(&many).unwrap();
    (0..2000).for_each(|number| fs::write(many.join(number.to_string()), "").unwrap());
    let transfer = Removal::plan(&there, &[remote(&many)]).unwrap().start();
    transfer.cancel();
    let report = finish(&transfer, None);
    assert_eq!(report.outcome, Outcome::Cancelled);
    assert_eq!(tree(&many).len() + report.done(), 2000);
    assert!(many.exists());
}
