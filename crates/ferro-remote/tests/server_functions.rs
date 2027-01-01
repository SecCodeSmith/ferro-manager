//! Tests for `openspec/changes/add-server-functions`.
#![allow(clippy::unwrap_used)]

mod common;

use std::ffi::OsStr;
use std::fs::{self, Permissions};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt, chown, symlink};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use common::{Server, run, text};
use ferro_core::{Error, Reason};
use ferro_remote::{Connection, SaveError, WorkingCopy};

fn names(folder: &Path) -> Vec<String> {
    let names = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name());
    let mut names: Vec<_> = names.map(|name| name.to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

/// A server with the file `home/a.conf`, and the file as a working copy.
fn edit() -> (Server, Arc<Connection>, WorkingCopy) {
    let server = Server::start();
    fs::write(server.path("home/a.conf"), "old").unwrap();
    fs::set_permissions(server.path("home/a.conf"), Permissions::from_mode(0o640)).unwrap();
    let connection = server.open();
    let copy =
        WorkingCopy::fetch(&connection, &server.path("home/a.conf"), &server.path("edit")).unwrap();
    (server, connection, copy)
}

fn read(server: &Server, name: &str) -> String {
    fs::read_to_string(server.path(name)).unwrap()
}

/// Scenario: Rename on a server
/// Scenario: New name is in use on a server
#[test]
fn rename() {
    let server = Server::start();
    let home = server.path("home");
    for name in ["a", "b"] {
        fs::write(home.join(name), name).unwrap();
    }
    fs::create_dir(home.join("folder")).unwrap();
    symlink("nowhere", home.join("link")).unwrap();
    let connection = server.open();
    let strange = OsStr::from_bytes(b"n\xff w");
    assert_eq!(connection.rename_item(&home.join("a"), strange), Ok(home.join(strange)));
    assert_eq!(fs::read(home.join(strange)).unwrap(), b"a");
    for (item, name) in [("folder", "other"), ("link", "link 2")] {
        connection.rename_item(&home.join(item), name.as_ref()).unwrap();
    }
    // A link that leads nowhere uses its name as well.
    for item in ["b", "other"] {
        for name in ["b", "other", "link 2"].into_iter().filter(|name| *name != item) {
            let result = connection.rename_item(&home.join(item), name.as_ref());
            assert_eq!(result, Err(Error::NameInUse(name.into())), "{item}");
        }
    }
    assert_eq!(fs::read(home.join("b")).unwrap(), b"b");
    for bad in ["", ".", "..", "x/y", "../x"] {
        let result = connection.rename_item(&home.join("b"), bad.as_ref());
        assert_eq!(result, Err(Error::BadName(bad.into())));
    }
    let gone = connection.rename_item(&home.join("gone"), "x".as_ref());
    assert!(matches!(gone, Err(Error::Path { reason: Reason::NotFound, .. })), "{gone:?}");
    assert_eq!(names(&home).len(), 4);
}

/// Scenario: New folder on a server
#[test]
fn new_folder() {
    let server = Server::start();
    let home = server.path("home");
    let connection = server.open();
    assert_eq!(connection.create_folder(&home, "My work".as_ref()), Ok(home.join("My work")));
    assert!(home.join("My work").is_dir());
    let again = connection.create_folder(&home, "My work".as_ref());
    assert_eq!(again, Err(Error::NameInUse("My work".into())));
    let bad = connection.create_folder(&home, "../x".as_ref());
    assert_eq!(bad, Err(Error::BadName("../x".into())));
}

/// Scenario: View a file on a server
/// Scenario: Not a file on a server
#[test]
fn view() {
    let server = Server::start();
    let home = server.path("home");
    fs::write(home.join("a"), "x".repeat(700_000)).unwrap();
    run("mkfifo", &[&text(&home.join("pipe"))]);
    let connection = server.open();
    assert_eq!(connection.read_beginning(&home.join("a"), 10).unwrap(), b"xxxxxxxxxx");
    assert_eq!(connection.read_beginning(&home.join("a"), 1 << 20).unwrap().len(), 700_000);
    for (item, word) in [("", "folder"), ("pipe", "special"), ("gone", "not exist")] {
        let error = connection.read_beginning(&home.join(item), 10).unwrap_err();
        assert!(error.to_string().contains(word), "{error}");
        let error = WorkingCopy::fetch(&connection, &home.join(item), &server.path("edit"));
        assert!(error.unwrap_err().to_string().contains(word));
    }
}

/// Scenario: Save an edited file
/// Scenario: The copy is cleaned up
#[test]
fn save() {
    let (server, connection, mut copy) = edit();
    let folder = copy.local_path().parent().unwrap().to_path_buf();
    assert_eq!(copy.local_path().file_name(), Some("a.conf".as_ref()));
    assert_eq!(folder.metadata().unwrap().mode() & 0o777, 0o700);
    assert_eq!(copy.local_path().metadata().unwrap().mode() & 0o777, 0o600);
    assert!(!copy.has_changes());
    for content in ["new", "newer", ""] {
        fs::write(copy.local_path(), content).unwrap();
        assert!(copy.has_changes());
        copy.save(false).unwrap();
        assert!(!copy.has_changes());
        assert_eq!(read(&server, "home/a.conf"), content);
    }
    // Many editors write a new file and rename it.
    fs::write(folder.join("tmp"), "renamed").unwrap();
    fs::rename(folder.join("tmp"), copy.local_path()).unwrap();
    assert!(copy.has_changes());
    copy.save(false).unwrap();
    assert_eq!(read(&server, "home/a.conf"), "renamed");
    assert_eq!(server.path("home/a.conf").metadata().unwrap().mode() & 0o777, 0o640);
    assert_eq!(names(&server.path("home")), ["a.conf"]);
    drop(copy);
    assert!(!folder.exists());

    symlink("a.conf", server.path("home/link")).unwrap();
    let edit = server.path("edit");
    let mut copy = WorkingCopy::fetch(&connection, &server.path("home/link"), &edit).unwrap();
    assert_eq!(copy.local_path().file_name(), Some("link".as_ref()));
    fs::write(copy.local_path(), "through the link").unwrap();
    copy.save(false).unwrap();
    assert!(server.path("home/link").is_symlink());
    assert_eq!(read(&server, "home/a.conf"), "through the link");
}

/// Scenario: File was changed on the server meanwhile
#[test]
fn changed_on_server() {
    let (server, _, mut copy) = edit();
    fs::write(server.path("home/a.conf"), "from somebody else").unwrap();
    fs::write(copy.local_path(), "mine").unwrap();
    assert_eq!(copy.save(false), Err(SaveError::ServerChanged));
    assert!(copy.has_changes());
    assert_eq!(read(&server, "home/a.conf"), "from somebody else");

    copy.save_as_other().unwrap();
    assert_eq!(names(&server.path("home")), ["a (2).conf", "a.conf"]);
    assert_eq!(read(&server, "home/a (2).conf"), "mine");
    assert_eq!(read(&server, "home/a.conf"), "from somebody else");
    // It goes on with the new file.
    fs::write(copy.local_path(), "mine again").unwrap();
    copy.save(false).unwrap();
    assert_eq!(read(&server, "home/a (2).conf"), "mine again");

    fs::remove_file(server.path("home/a (2).conf")).unwrap();
    fs::write(copy.local_path(), "after removal").unwrap();
    assert_eq!(copy.save(false), Err(SaveError::ServerChanged));
    copy.save(true).unwrap();
    assert_eq!(read(&server, "home/a (2).conf"), "after removal");
    fs::write(server.path("home/a (2).conf"), "x").unwrap();
    fs::write(copy.local_path(), "replaced").unwrap();
    copy.save(true).unwrap();
    assert_eq!(read(&server, "home/a (2).conf"), "replaced");
}

/// Scenario: Folder or owner is protected
#[test]
fn protected() {
    let (server, _, mut copy) = edit();
    let (home, file) = (server.path("home"), server.path("home/a.conf"));
    let is_root = file.metadata().unwrap().uid() == 0;
    if is_root {
        chown(&file, Some(4321), Some(1234)).unwrap();
        fs::write(copy.local_path(), "same owner").unwrap();
        copy.save(false).unwrap();
        let meta = file.metadata().unwrap();
        assert_eq!((meta.uid(), meta.gid(), meta.mode() & 0o777), (4321, 1234, 0o640));
        assert_eq!(read(&server, "home/a.conf"), "same owner");
    }
    // Permissions do not stop root, but this mark does.
    let protect = |on: bool| {
        if is_root {
            let mark = if on { "+i" } else { "-i" };
            return Command::new("chattr").arg(mark).arg(&home).status().unwrap().success();
        }
        fs::set_permissions(&home, Permissions::from_mode(if on { 0o555 } else { 0o755 })).unwrap();
        true
    };
    if !protect(true) {
        return eprintln!("left out: this file system cannot protect a folder from root");
    }
    let number = file.metadata().unwrap().ino();
    fs::write(copy.local_path(), "written into").unwrap();
    let result = copy.save(false);
    protect(false);
    assert_eq!(result, Ok(()));
    assert_eq!((read(&server, "home/a.conf"), names(&home).len()), ("written into".into(), 1));
    assert_eq!(file.metadata().unwrap().ino(), number);
}

/// Scenario: Connection is lost while editing
#[test]
fn lost() {
    let (server, connection, mut copy) = edit();
    let folder = copy.local_path().parent().unwrap().to_path_buf();
    fs::write(copy.local_path(), "mine").unwrap();
    connection.close();
    assert!(matches!(copy.save(false), Err(SaveError::Failed(_))));
    assert_eq!(read(&server, "home/a.conf"), "old");
    copy.use_connection(server.open());
    copy.save(false).unwrap();
    assert_eq!(read(&server, "home/a.conf"), "mine");

    fs::write(copy.local_path(), "not saved").unwrap();
    drop(copy);
    assert_eq!(fs::read_to_string(folder.join("a.conf")).unwrap(), "not saved");
}
