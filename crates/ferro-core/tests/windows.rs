//! Scenarios of the `windows` specification. Each test names its scenario.
#![cfg(windows)]
#![allow(missing_docs)]
mod common;

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use common::*;
use ferro_core::{Answer, Error, Kind, Note, Options, Reason, Request, Status};
use winsafe::co::FILE_ATTRIBUTE as Attribute;

const READ_ONLY: u32 = 1;

/// Opens a file as a program does that lets nobody else use it.
fn keep_for_itself(path: &Path) -> File {
    OpenOptions::new().read(true).share_mode(0).open(path).expect("open")
}

fn attributes(path: &Path) -> u32 {
    details(&fs::symlink_metadata(path).expect("meta"))
}

fn names_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .expect("folder")
        .map(|entry| entry.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn delete_all(w: &World, path: PathBuf) -> ferro_core::Report {
    let engine = w.engine();
    let plan = engine.plan(Request::Delete(vec![path])).expect("plan");
    let options = Options { confirmed_items: Some(plan.item_count()), ..Options::default() };
    engine.start(plan, options).expect("start").wait()
}

/// Scenario: Names that differ only in case
#[test]
fn names_that_differ_only_in_case() {
    let w = World::new();
    write(w.from.join("a.txt"), "x");
    write(w.from.join("dir/b"), "y");
    for (old, new) in [("a.txt", "A.txt"), ("dir", "DIR")] {
        let request = Request::Rename { source: w.from.join(old), name: new.into() };
        let report = w.run(request);
        if is_wine() {
            // Wine says that it is done, but the name stays. This must not count as a success.
            assert_eq!(report.failed(), 1);
            assert_eq!(names_in(&w.from), ["a.txt", "dir"]);
            continue;
        }
        assert_eq!(report.done(), 1, "{report:#?}");
        assert!(names_in(&w.from).contains(&new.to_string()), "{:?}", names_in(&w.from));
        assert_eq!(w.undo_last().done(), 1);
        assert_eq!(names_in(&w.from), ["a.txt", "dir"]);
    }
    assert_eq!((read(w.from.join("a.txt")), read(w.from.join("dir/b"))), ("x".into(), "y".into()));
}

/// Another case is the same item, not a new one.
#[test]
fn another_case_is_no_way_around_the_checks() {
    let w = World::new();
    write(w.from.join("dir/sub/a"), "x");
    let upper = |path: PathBuf| PathBuf::from(path.to_string_lossy().to_uppercase());
    let sources = vec![upper(w.from.join("dir/sub/a"))];
    let request = Request::Copy { sources, target: w.from.join("dir/sub") };
    assert!(matches!(w.engine().plan(request), Err(Error::SameItem(_))));
    for moving in [false, true] {
        let (sources, target) = (vec![upper(w.from.join("dir"))], w.from.join("dir/sub"));
        let request = if moving {
            Request::Move { sources, target }
        } else {
            Request::Copy { sources, target }
        };
        assert!(matches!(w.engine().plan(request), Err(Error::IntoItself(_))));
    }
    // A file with the name in another case is a conflict.
    write(w.from.join("b"), "new");
    write(w.to.join("B"), "old");
    let report = w.run_with(w.copy(&["b"]), Options::default(), |_| Answer::Skip);
    assert_eq!(report.skipped(), 1);
    assert_eq!(read(w.to.join("B")), "old");
}

/// Scenario: Junction in a folder
#[test]
fn junction_in_a_folder() {
    if !has_links() {
        return;
    }
    for to_trash in [false, true] {
        let w = World::new();
        write(w.root.join("outside/keep"), "x");
        write(w.from.join("a/deep/file"), "y");
        make_junction(w.root.join("outside"), w.from.join("a/deep/junction")).expect("junction");
        link_folder(w.root.join("outside"), w.from.join("a/deep/link")).expect("link");
        let report = if to_trash {
            w.run(Request::Trash(vec![w.from.join("a")]))
        } else {
            delete_all(&w, w.from.join("a"))
        };
        assert_eq!(report.failed(), 0, "{report:#?}");
        assert!(gone(w.from.join("a")));
        assert_eq!(read(w.root.join("outside/keep")), "x");
    }
}

#[test]
fn junction_is_copied_and_moved_as_a_link() {
    if !has_links() {
        return;
    }
    let w = World::new();
    let outside = w.root.join("outside");
    write(outside.join("keep"), "x");
    fs::create_dir(w.from.join("a")).expect("dir");
    make_junction(&outside, w.from.join("a/junction")).expect("junction");
    let report = w.run(w.copy(&["a"]));
    assert_eq!(report.done(), 2, "{report:#?}");
    let copy = w.to.join("a/junction");
    assert_eq!(real_path(&copy), outside);
    assert!(junction::exists(&copy).expect("a junction, not a symbolic link"));
    assert_eq!(read(outside.join("keep")), "x");
    // A path through a junction means the item in the real folder, as on Linux.
    let report = w.run(Request::Trash(vec![w.from.join("a/junction/keep")]));
    assert_eq!(report.items[0].source, outside.join("keep"), "{report:#?}");
    assert_eq!(w.run(Request::Restore(w.trashed())).done(), 1);
    assert_eq!(read(outside.join("keep")), "x");

    if let Some(other) = World::two_disks() {
        fs::create_dir(other.from.join("a")).expect("dir");
        make_junction(&outside, other.from.join("a/junction")).expect("junction");
        let report = other.run(other.moving(&["a"]));
        assert_eq!(report.failed(), 0, "{report:#?}");
        assert!(gone(other.from.join("a")));
        assert_eq!(real_path(&other.to.join("a/junction")), outside);
        assert_eq!(read(outside.join("keep")), "x");
    }
}

/// Scenario: File in use
#[test]
fn file_in_use() {
    for job in ["copy", "move", "trash", "delete"] {
        let w = World::new();
        write(w.from.join("1"), "used");
        write(w.from.join("2"), "free");
        let used = keep_for_itself(&w.from.join("1"));
        let paths = vec![w.from.join("1"), w.from.join("2")];
        let report = match job {
            "copy" => w.run(w.copy(&["1", "2"])),
            "move" => w.run(w.moving(&["1", "2"])),
            "trash" => w.run(Request::Trash(paths)),
            _ => {
                let options = Options { confirmed_items: Some(2), ..Options::default() };
                w.run_with(Request::Delete(paths), options, |q| panic!("{q:?}"))
            }
        };
        assert_eq!((report.failed(), report.done()), (1, 1), "{job}: {report:#?}");
        let Some(Reason::System(text)) = &report.items[0].reason else {
            panic!("{job}: {report:#?}")
        };
        assert!(text.contains("another program"), "{job}: {text}");
        drop(used);
        assert_eq!(read(w.from.join("1")), "used");
        no_temporary_files(&w.to);
    }
}

#[test]
fn folder_with_an_open_file_stays_whole() {
    for job in ["move", "trash"] {
        let w = World::new();
        write(w.from.join("dir/1"), "used");
        write(w.from.join("dir/2"), "free");
        let used = keep_for_itself(&w.from.join("dir/1"));
        let request = match job {
            "move" => w.moving(&["dir"]),
            _ => Request::Trash(vec![w.from.join("dir")]),
        };
        let report = w.run_with(request, Options::default(), |q| panic!("{q:?}"));
        drop(used);
        if report.failed() == 0 {
            // Wine renames such a folder, as Linux does.
            assert!(std::env::var_os("GITHUB_ACTIONS").is_none(), "{job}: {report:#?}");
            continue;
        }
        assert_eq!(read(w.from.join("dir/1")), "used");
        assert_eq!(read(w.from.join("dir/2")), "free");
        assert_eq!((walk(&w.to).len(), w.trashed().len()), (0, 0));
    }
}

/// Scenario: Long paths
#[test]
fn long_paths() {
    let w = World::new();
    let part = "long name ".repeat(9) + "end";
    let deep: PathBuf = ["tree", &part, &part, &part, "file.txt"].iter().collect();
    write(w.from.join(&deep), "deep");
    assert!(w.from.join(&deep).as_os_str().len() > 300);
    let before = snapshot(&w.from);

    assert_eq!(w.run(w.copy(&["tree"])).failed(), 0);
    assert_eq!(snapshot(&w.to), before);
    w.undo_last();
    assert_eq!(walk(&w.to).len(), 0);
    assert_eq!(w.run(w.moving(&["tree"])).failed(), 0);
    assert_eq!(snapshot(&w.to), before);
    assert_eq!(w.undo_last().failed(), 0);

    let file = w.from.join(&deep);
    let request = Request::Rename { source: file.clone(), name: "other.txt".into() };
    assert_eq!(w.run(request).done(), 1);
    assert_eq!(w.undo_last().done(), 1);
    assert_eq!(w.run(Request::Trash(vec![file.clone()])).done(), 1);
    assert!(gone(&file));
    let entry = w.trashed().into_iter().find(|entry| entry.original == file).expect("entry");
    assert_eq!(w.run(Request::Restore(vec![entry])).done(), 1);
    assert_eq!(snapshot(&w.from), before);
    assert_eq!(delete_all(&w, w.from.join("tree")).failed(), 0);
    assert_eq!(walk(&w.from).len(), 0);
}

/// A world that uses the real Recycle Bin of its drive.
fn world_with_bin() -> Option<World> {
    let mut w = World::new();
    w.config.home_trash = PathBuf::new();
    let bin = w.root.ancestors().last()?.join("$Recycle.Bin");
    let has_bin = bin.exists();
    assert!(has_bin || std::env::var_os("GITHUB_ACTIONS").is_none(), "no Recycle Bin");
    if !has_bin {
        eprintln!("skipped: no Recycle Bin");
    }
    has_bin.then_some(w)
}

/// Where Explorer says that the items in the bin came from. `None` without PowerShell.
fn ask_explorer(name: &str) -> Option<String> {
    let script = format!(
        "(New-Object -ComObject Shell.Application).NameSpace(10).Items() | \
         Where-Object {{ $_.Name -like '{name}*' }} | \
         ForEach-Object {{ $_.ExtendedProperty('System.Recycle.DeletedFrom') }}"
    );
    let asked = Command::new("powershell").args(["-NoProfile", "-Command", &script]).output();
    let answer = asked.ok().filter(|answer| answer.status.success());
    let text = answer.map(|answer| String::from_utf8_lossy(&answer.stdout).trim().to_string());
    let text = text.filter(|text| !text.is_empty());
    assert!(text.is_some() || std::env::var_os("GITHUB_ACTIONS").is_none(), "Explorer has no item");
    text
}

/// Scenario: Move to the Recycle Bin
#[test]
fn move_to_the_recycle_bin() {
    let Some(w) = world_with_bin() else { return };
    let name = format!("ferro-test-{}", std::process::id());
    let file = w.from.join(format!("{name}.txt"));
    write(&file, "x");
    write(w.from.join("dir/inside"), "y");
    let number = item_number(&file);
    let report = w.run(Request::Trash(vec![file.clone(), w.from.join("dir")]));
    assert_eq!(report.done(), 2, "{report:#?}");
    assert!(gone(&file));

    let entries = w.trashed();
    assert_eq!(entries.len(), 2, "{entries:#?}");
    let entry = entries.iter().find(|entry| entry.original == file).expect("entry");
    assert_eq!((entry.kind, entry.deleted.len()), (Kind::File, 19));
    assert_eq!(item_number(&entry.stored), number, "nothing is copied");
    let stored = entry.stored.file_name().and_then(OsStr::to_str).expect("name");
    assert!(stored.starts_with("$R") && stored.ends_with(".txt") && stored.len() == 12, "{stored}");
    let info = fs::read(info_of(&entry.stored)).expect("information");
    assert_eq!((info[0], info[8]), (2, 1));
    let person = entry.stored.parent().expect("folder of the person");
    assert!(person.file_name().is_some_and(|name| name.to_string_lossy().starts_with("S-1-")));
    if let Some(folder) = ask_explorer(&name) {
        assert_eq!(real_path(Path::new(&folder)), w.from);
    }

    assert_eq!(w.run(Request::Restore(entries)).done(), 2);
    assert_eq!((read(&file), read(w.from.join("dir/inside"))), ("x".into(), "y".into()));
    assert_eq!(w.trashed().len(), 0);
    // The same through undo.
    assert_eq!(w.run(Request::Trash(vec![file.clone()])).done(), 1);
    assert_eq!(w.undo_last().done(), 1);
    assert_eq!(read(&file), "x");
    assert_eq!(w.trashed().len(), 0);
}

#[test]
fn item_at_the_top_of_a_drive_goes_to_the_bin() {
    let Some(w) = world_with_bin() else { return };
    let top = w.root.ancestors().last().expect("drive");
    let file = top.join(format!("ferro-test-top-{}", std::process::id()));
    if fs::write(&file, "x").is_err() {
        return;
    }
    assert_eq!(w.run(Request::Trash(vec![file.clone()])).done(), 1);
    assert!(gone(&file));
    assert_eq!(w.undo_last().done(), 1);
    assert_eq!(read(&file), "x");
    fs::remove_file(&file).expect("clean");
}

/// Scenario: Drive without a Recycle Bin
#[test]
fn drive_without_a_recycle_bin() {
    let Some(mut w) = world_with_bin() else { return };
    // A network drive has none. Windows shares its drives with administrators.
    let text = w.from.to_string_lossy().into_owned();
    let shared = PathBuf::from(format!(r"\\localhost\{}$\{}", &text[..1], &text[3..]));
    let base = std::env::var_os("FERRO_TEST_NO_BIN").map(PathBuf::from);
    let folder = base.or(shared.exists().then_some(shared));
    let Some(folder) = folder else {
        eprintln!("skipped: every drive has a Recycle Bin");
        return;
    };
    w.from = folder;
    let file = w.from.join("ferro-no-bin");
    write(&file, "x");
    let report = w.run(Request::Trash(vec![file.clone()]));
    assert_eq!(report.items[0].reason, Some(Reason::TrashUnavailable));
    assert_eq!(read(&file), "x");
    fs::remove_file(&file).expect("clean");
}

/// Items that Explorer removed, also in the format before Windows 10.
#[test]
fn items_of_explorer_are_listed_and_restored() {
    let w = World::new();
    let bin = &w.config.home_trash;
    let original = w.from.join("old.txt");
    let mut info = vec![0u8; 24];
    info[0] = 1;
    info[16..24].copy_from_slice(&133_000_000_000_000_000u64.to_le_bytes());
    let text = original.to_str().expect("text");
    info.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    info.resize(24 + 520, 0);
    write(bin.join("$IABC123.txt"), &info);
    write(bin.join("$RABC123.txt"), "from Explorer");
    write(bin.join("$IBROKEN.txt"), "no information");
    write(bin.join("$RBROKEN.txt"), "x");
    write(bin.join("desktop.ini"), "x");
    let entries = w.trashed();
    assert_eq!(entries.len(), 1, "{entries:#?}");
    assert_eq!(entries[0].original, original);
    assert!(entries[0].deleted.starts_with("2022-06-"), "{}", entries[0].deleted);
    assert_eq!(w.run(Request::Restore(entries)).done(), 1);
    assert_eq!(read(&original), "from Explorer");
    assert!(gone(bin.join("$IABC123.txt")));
}

#[test]
fn attributes_time_and_download_mark_are_kept() {
    for moving in [false, true] {
        let w = if moving { World::two_disks() } else { Some(World::new()) };
        let Some(w) = w else { return };
        let (source, copy) = (w.from.join("a.exe"), w.to.join("a.exe"));
        write(&source, "program");
        let mark = |path: &Path| PathBuf::from(format!("{}:Zone.Identifier", path.display()));
        // Wine has no such parts next to the content.
        let has_marks = fs::write(mark(&source), "[ZoneTransfer]\r\nZoneId=3\r\n").is_ok()
            && names_in(&w.from) == ["a.exe"];
        assert!(has_marks || std::env::var_os("GITHUB_ACTIONS").is_none(), "no marks");
        let old = SystemTime::UNIX_EPOCH + Duration::new(1_000_000_000, 123_456_700);
        File::options().write(true).open(&source).expect("open").set_modified(old).expect("time");
        set_attributes(&source, &[Attribute::READONLY, Attribute::HIDDEN]);
        let before = attributes(&source);

        let report = w.run(if moving { w.moving(&["a.exe"]) } else { w.copy(&["a.exe"]) });
        assert_eq!((report.done(), &report.items[0].notes), (1, &vec![]), "{report:#?}");
        assert_eq!(read(&copy), "program");
        assert_eq!(attributes(&copy), before);
        assert_eq!(fs::metadata(&copy).expect("meta").modified().expect("time"), old);
        if has_marks {
            assert_eq!(read(mark(&copy)), "[ZoneTransfer]\r\nZoneId=3\r\n");
        }
        assert_eq!(gone(&source), moving);
        // The temporary folder can be removed only without read-only files.
        for file in [source, copy].iter().filter(|file| !gone(file)) {
            set_attributes(file, &[]);
        }
    }
}

/// Scenario: Detail is not supported
#[test]
fn lost_download_mark_is_reported() {
    let mut w = World::new();
    write(w.from.join("a"), "x");
    w.probe(|name, _| (name == "details.attribute").then_some(ENOTSUP));
    let report = w.run(w.copy(&["a"]));
    assert_eq!(report.items[0].status, Status::Done);
    assert_eq!(report.items[0].notes, [Note::Attributes(vec!["Zone.Identifier".into()])]);
}

#[test]
fn read_only_files_can_be_replaced_and_removed() {
    let w = World::new();
    for name in ["a", "b", "c"] {
        write(w.from.join(name), "new");
        set_attributes(&w.from.join(name), &[Attribute::READONLY]);
    }
    write(w.to.join("a"), "old");
    set_attributes(&w.to.join("a"), &[Attribute::READONLY]);
    let options = Options { on_conflict: Some(Answer::Overwrite), ..Options::default() };
    let report = w.run_with(w.copy(&["a"]), options.clone(), |q| panic!("{q:?}"));
    assert_eq!(report.done(), 1, "{report:#?}");
    assert_eq!((read(w.to.join("a")), attributes(&w.to.join("a"))), ("new".into(), READ_ONLY));
    let old = &w.trashed()[0].stored;
    assert_eq!((read(old), attributes(old)), ("old".into(), READ_ONLY));

    assert_eq!(delete_all(&w, w.from.join("b")).done(), 1);
    assert!(gone(w.from.join("b")));

    // Another program uses the file, so it stays as it was.
    let used = keep_for_itself(&w.from.join("c"));
    assert_eq!(delete_all(&w, w.from.join("c")).failed(), 1);
    drop(used);
    assert_eq!(attributes(&w.from.join("c")), READ_ONLY);

    // Without a trash, the person can choose to replace.
    let mut w2 = World::new();
    write(w2.from.join("a"), "new");
    write(w2.to.join("a"), "old");
    set_attributes(&w2.to.join("a"), &[Attribute::READONLY]);
    w2.probe(|name, _| (name == "trash.find").then_some(EPERM));
    w2.run_with(w2.copy(&["a"]), options, |_| Answer::ReplacePermanently);
    assert_eq!(read(w2.to.join("a")), "new");
    for file in walk(&w.root).iter().filter(|path| path.is_file()) {
        set_attributes(file, &[]);
    }
}

/// Scenario: A name that is not possible
#[test]
fn names_that_windows_cannot_store() {
    let w = World::new();
    write(w.from.join("a"), "x");
    for name in ["a:b", "end.", "end ", "CON", "nul.txt", "a?", r"..\up", r"C:\up"] {
        let bad = Some(Error::BadName(name.into()));
        let rename = Request::Rename { source: w.from.join("a"), name: name.into() };
        assert_eq!(w.engine().plan(rename).err(), bad);
        let folder = Request::NewFolder { parent: w.from.clone(), name: name.into() };
        assert_eq!(w.engine().plan(folder).err(), bad);
    }
    assert_eq!(names_in(&w.from), ["a"]);
}

/// Linux or another program can have made an item that Explorer cannot open or remove.
#[test]
fn items_with_strange_names_are_handled() {
    let w = World::new();
    for name in ["end.", "end ", "NUL"] {
        let verbatim = PathBuf::from(format!(r"\\?\{}\{name}", w.from.display()));
        fs::write(&verbatim, name).expect("write");
        let verbatim = PathBuf::from(format!(r"\\?\{}\{name}", w.to.display()));
        assert_eq!(w.run(w.copy(&[name])).done(), 1, "{name}");
        assert_eq!(read(&verbatim), name);
        assert_eq!(delete_all(&w, w.to.join(name)).done(), 1, "{name}");
        assert!(gone(&verbatim));
    }
    assert_eq!(names_in(&w.from).len(), 3);
}
