//! Tests for `openspec/changes/add-remote-connections/specs/ssh-keys`.
#![allow(clippy::unwrap_used)]

mod common;

use std::fs;
use std::path::Path;

use common::{Server, local_mode, run, server_mode, set_mode, succeeds, text};
use ferro_remote::{Authorized, Error, Keys};

/// `ssh-keygen` prints the public key if the passphrase is right.
fn opens(path: &Path, passphrase: &str) -> bool {
    // OpenSSH refuses a key that others can read, and Wine cannot create it in another way.
    if cfg!(windows) {
        set_mode(path, 0o600);
    }
    succeeds("ssh-keygen", &["-y", "-P", passphrase, "-f", &text(path)])
}

/// Scenario: List keys
#[test]
fn list() {
    let dir = common::make_root();
    let keys = Keys::new(dir.path().join(".ssh"));
    assert_eq!(keys.list().unwrap(), []);
    keys.create("b_plain", "", "").unwrap();
    keys.create("a_safe", "anna@home", "secret").unwrap();
    let make = |name: &str, more: &[&str]| {
        let path = text(&keys.folder().join(name));
        run("ssh-keygen", &[&["-q", "-N", "", "-C", "made", "-f", &path], more].concat());
    };
    make("c_rsa", &["-t", "rsa", "-b", "2048"]);
    make("d_ecdsa", &["-t", "ecdsa"]);
    make("e_old", &["-t", "rsa", "-b", "2048", "-m", "PEM"]);
    fs::write(keys.folder().join("config"), "Host x\n").unwrap();
    fs::write(keys.folder().join("known_hosts"), "").unwrap();
    fs::create_dir(keys.folder().join("folder")).unwrap();
    set_mode(&keys.folder().join("b_plain"), 0o644);

    let list = keys.list().unwrap();
    let seen: Vec<_> = list
        .iter()
        .map(|key| (key.name.as_str(), key.kind.as_str(), key.protected, key.exposed))
        .collect();
    let expected = [
        ("a_safe", "Ed25519", Some(true), false),
        ("b_plain", "Ed25519", Some(false), cfg!(unix)),
        ("c_rsa", "RSA", Some(false), false),
        ("d_ecdsa", "ECDSA", Some(false), false),
        ("e_old", "RSA", None, false),
    ];
    assert_eq!(seen, expected);
    assert_eq!(list[0].comment, "anna@home");
    for key in list {
        let shown = run("ssh-keygen", &["-l", "-f", &text(&key.path)]);
        assert!(shown.contains(&key.fingerprint), "{shown}");
    }
}

/// Scenario: Create a key
#[test]
fn create() {
    let dir = common::make_root();
    let keys = Keys::new(dir.path().join(".ssh"));
    let key = keys.create("id_new", "anna@home", "blue whale").unwrap();
    assert_eq!((local_mode(keys.folder(), 0o700), local_mode(&key.path, 0o600)), (0o700, 0o600));
    assert!(opens(&key.path, "blue whale"));
    assert!(!opens(&key.path, "") && !opens(&key.path, "red whale"));
    let line = fs::read_to_string(keys.folder().join("id_new.pub")).unwrap();
    assert_eq!(line, format!("{}\n", key.public));
    assert!(line.starts_with("ssh-ed25519 ") && line.ends_with(" anna@home\n"));
    let other = keys.create("id_other", "", "").unwrap();
    assert_ne!(other.fingerprint, key.fingerprint);
}

/// Scenario: Key name is in use
#[test]
fn name_in_use() {
    let dir = common::make_root();
    let keys = Keys::new(dir.path());
    fs::write(dir.path().join("one"), "mine").unwrap();
    fs::write(dir.path().join("two.pub"), "mine").unwrap();
    for name in ["one", "two"] {
        assert!(matches!(keys.create(name, "", ""), Err(Error::Exists(_))), "{name}");
    }
    for name in ["", "../x", "a b", "-f", ".hidden", "x.pub", "config", "authorized_keys"] {
        assert!(matches!(keys.create(name, "", ""), Err(Error::Invalid(_))), "{name}");
    }
    // Windows uses these names for devices, and does not care about capital letters.
    for name in
        ["con", "NUL.txt", "end.", "Known_Hosts", "x.PUB"].into_iter().filter(|_| cfg!(windows))
    {
        assert!(matches!(keys.create(name, "", ""), Err(Error::Invalid(_))), "{name}");
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    assert_eq!(fs::read(dir.path().join("one")).unwrap(), b"mine");
}

/// Scenario: Import a key
#[test]
fn import() {
    let dir = common::make_root();
    let from = dir.path().join("id_work");
    run("ssh-keygen", &["-q", "-t", "rsa", "-N", "pass", "-C", "work", "-f", &text(&from)]);
    set_mode(&from, 0o644);
    let before = fs::read(&from).unwrap();
    let keys = Keys::new(dir.path().join(".ssh"));
    let key = keys.import(&from).unwrap();
    assert_eq!((local_mode(&key.path, 0o600), key.protected), (0o600, Some(true)));
    assert!(opens(&key.path, "pass"));
    assert_eq!(key.comment, "work");
    assert_eq!(fs::read(&from).unwrap(), before);
    fs::write(dir.path().join("notes"), "no key").unwrap();
    assert!(matches!(keys.import(&dir.path().join("notes")), Err(Error::KeyFormat(_))));
}

/// Scenario: Change a passphrase
#[test]
fn change_passphrase() {
    let dir = common::make_root();
    let keys = Keys::new(dir.path());
    let path = keys.create("id", "", "old").unwrap().path;
    let before = fs::read(&path).unwrap();
    assert_eq!(Keys::change_passphrase(&path, "wrong", "new"), Err(Error::Passphrase));
    assert_eq!(fs::read(&path).unwrap(), before);
    Keys::change_passphrase(&path, "old", "new").unwrap();
    assert!(opens(&path, "new") && !opens(&path, "old"));
    assert_eq!(local_mode(&path, 0o600), 0o600);
    Keys::change_passphrase(&path, "new", "").unwrap();
    assert!(opens(&path, "") && !Keys::is_protected(&path).unwrap());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2, "no temporary file is left");
}

/// Scenario: Allow a key
#[test]
fn allow() {
    let server = Server::start();
    let connection = server.open();
    let keys = server.keys();
    let first = keys.create("first", "", "").unwrap();
    let second = keys.create("second", "two words", "").unwrap();
    assert_eq!(connection.authorize_key(&first).unwrap(), Authorized::Added);
    let file = server.path("home/.ssh/authorized_keys");
    assert_eq!(
        (server_mode(&server.path("home/.ssh"), 0o700), server_mode(&file, 0o600)),
        (0o700, 0o600)
    );
    fs::write(&file, format!("# mine\n{}", first.public.trim())).unwrap();
    for expected in [Authorized::Added, Authorized::AlreadyThere] {
        assert_eq!(connection.authorize_key(&second).unwrap(), expected);
    }
    assert_eq!(connection.authorize_key(&first).unwrap(), Authorized::AlreadyThere);
    let content = fs::read_to_string(&file).unwrap();
    assert_eq!(content, format!("# mine\n{}\n{}\n", first.public, second.public));
}
