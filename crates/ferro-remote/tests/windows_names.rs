//! Tests for `openspec/changes/add-windows/specs/windows`, "Names from servers", with a server.
#![cfg(windows)]
#![allow(clippy::unwrap_used)]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use common::{Server, succeeds};
use ferro_core::{Answer, Event, Reason, Report, Status};
use ferro_remote::{Connection, Place, Removal, Transfer, WorkingCopy};

fn finish(transfer: &Transfer, answer: Answer) -> Report {
    loop {
        match transfer.event() {
            Event::Ended => return transfer.report().unwrap(),
            Event::Question(_) => transfer.answer(answer, false),
        }
    }
}

/// Every path below a folder, with the content of files.
fn tree(root: &Path) -> BTreeMap<PathBuf, String> {
    let mut found = BTreeMap::new();
    let mut open = vec![root.to_path_buf()];
    while let Some(folder) = open.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            let is_folder = path.is_dir();
            let content = if is_folder { "".into() } else { fs::read_to_string(&path).unwrap() };
            found.insert(path.strip_prefix(root).unwrap().to_path_buf(), content);
            if is_folder {
                open.push(path);
            }
        }
    }
    found
}

/// Creates files in `home/odd`. The content is the name. Returns false if the disk of the server
/// cannot have one of them, which is so for some names if the server runs on Windows.
fn create(server: &Server, names: &[&str]) -> bool {
    let folder = server.there("home/odd");
    let folder = folder.to_str().unwrap();
    let script = r#"cd "$1" && shift && for name; do
        name=$(printf "%b" "$name") || exit 1
        case $name in */*) mkdir -p -- "${name%/*}" ;; esac
        printf "%s" "$name" > "$name" && [ "$(ls -A | wc -l)" != 0 ] || exit 1; done"#;
    fs::create_dir_all(server.path("home/odd")).unwrap();
    succeeds("bash", &[&["-c", script, "bash", folder], names].concat())
}

fn copy(server: &Server, connection: &std::sync::Arc<Connection>, answer: Answer) -> Report {
    let there = Place::on(connection, server.there("home"));
    let here = Place::local(server.path("local"));
    let sources = vec![server.there("home/odd")];
    finish(&Transfer::start(&there, sources, &here, None).unwrap(), answer)
}

/// Scenario: Name that Windows cannot store
#[test]
fn names_that_windows_cannot_store() {
    let server = Server::start();
    let all =
        create(&server, &["a:b", "C:x", "CON", "nul.txt", "end.", "12:30", "a?", "good", "sub/ok"]);
    if !all {
        return eprintln!("left out: the disk of the server cannot have these names");
    }
    let connection = server.open();
    let report = copy(&server, &connection, Answer::ReplacePermanently);
    assert_eq!((report.done(), report.failed()), (4, 7), "{report:?}");
    for item in report.items.iter().filter(|item| item.status == Status::Failed) {
        let reason = item.reason.as_ref().unwrap().to_string();
        assert!(reason.contains("cannot be a name on Windows"), "{reason}");
    }
    assert!(report.items.iter().any(|item| {
        item.reason.as_ref().is_some_and(|reason| reason.to_string().contains("“C:x”"))
    }));
    let found: Vec<_> = tree(&server.path("local")).into_keys().collect();
    let expected = [r"odd", r"odd\good", r"odd\sub", r"odd\sub\ok"];
    assert_eq!(found, expected.map(PathBuf::from));

    // On the server these names are normal ones.
    let at = server.there("home/odd");
    for name in ["a:b", "C:x", "CON", "end."] {
        let item = connection.list_folder(&at).unwrap();
        let item =
            item.iter().find(|item| item.name.to_str().unwrap().replace('\u{f03a}', ":") == name);
        let path = at.join(&item.unwrap().name);
        assert_eq!(connection.read_beginning(&path, 100).unwrap(), name.as_bytes());
        let new = connection.rename_item(&path, "C:new".as_ref()).unwrap();
        assert_eq!(connection.read_beginning(&new, 100).unwrap(), name.as_bytes());
        assert!(WorkingCopy::fetch(&connection, &new, &server.path("edit")).is_err());
        connection.rename_item(&new, name.as_ref()).unwrap();
    }
    let there = Place::on(&connection, server.there("home"));
    let report = finish(&Removal::plan(&there, &[at]).unwrap().start(), Answer::Skip);
    assert_eq!((report.done(), report.failed()), (11, 0), "{report:?}");
}

/// Scenario: Name that leads to another folder
#[test]
fn names_that_lead_to_another_folder() {
    let server = Server::start();
    // `\\134` is a backslash, and `\\377` is never part of UTF-8.
    let odd =
        [r"..\134evil", r"x\134..\134..\134evil", r"\134evil", r"C:\134evil", r"bad\377", "good"];
    if !create(&server, &odd) {
        return eprintln!("left out: the disk of the server cannot have these names");
    }
    let connection = server.open();
    let count = || common::run("find", &[&common::text(server.dir.path())]).lines().count();
    let before = count();
    let report = copy(&server, &connection, Answer::ReplacePermanently);
    assert_eq!((report.done(), report.failed()), (2, 5), "{report:?}");
    let found: Vec<_> = tree(&server.path("local")).into_keys().collect();
    assert_eq!(found, [PathBuf::from("odd"), r"odd\good".into()]);
    assert_eq!(count(), before + 2, "nothing else is new");

    // Nothing else is removed in the place of such an item either.
    let there = Place::on(&connection, server.there("home"));
    let removal = Removal::plan(&there, &[server.there("home/odd")]).unwrap();
    assert_eq!(removal.item_count(), 7);
    let report = finish(&removal.start(), Answer::Skip);
    assert_eq!((report.done(), report.skipped(), report.failed()), (1, 1, 5), "{report:?}");
}

/// Scenario: Name that Windows cannot store
#[test]
fn names_that_differ_only_in_case() {
    for answer in [Answer::ReplacePermanently, Answer::KeepBoth, Answer::Skip] {
        let server = Server::start();
        if !create(&server, &["a.txt", "A.txt", "b"])
            || !succeeds(
                "bash",
                &[
                    "-c",
                    "[ $(ls $1 | wc -l) = 3 ]",
                    "bash",
                    server.there("home/odd").to_str().unwrap(),
                ],
            )
        {
            return eprintln!("left out: the disk of the server ignores the case");
        }
        let connection = server.open();
        // An older file of the person may be replaced, if they say so.
        fs::create_dir(server.path("local/odd")).unwrap();
        fs::write(server.path("local/odd/B"), "old").unwrap();
        let report = copy(&server, &connection, answer);
        let found = tree(&server.path("local/odd"));
        let has = |text: &str| found.values().filter(|content| *content == text).count();
        match answer {
            Answer::ReplacePermanently => {
                assert_eq!((report.done(), report.failed()), (3, 1), "{report:?}");
                assert_eq!((has("A.txt"), has("a.txt"), has("b"), has("old")), (1, 0, 1, 0));
            }
            Answer::KeepBoth => {
                assert_eq!(report.done(), 4, "{report:?}");
                assert_eq!((has("A.txt"), has("a.txt"), has("b"), has("old")), (1, 1, 1, 1));
            }
            _ => {
                assert_eq!((report.done(), report.skipped()), (2, 2), "{report:?}");
                assert_eq!((has("A.txt"), has("b"), has("old")), (1, 0, 1));
                assert!(report.items.iter().any(|item| item.reason == Some(Reason::Chosen)));
            }
        }
    }
}
