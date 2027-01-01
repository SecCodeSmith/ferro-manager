#![allow(clippy::unwrap_used)]

use std::os::unix::fs::{MetadataExt, PermissionsExt, chown, symlink};

use super::*;
use crate::tools::testing::server::Server;
use crate::tools::testing::{Files, follow, press, read_form};
use crate::tools::{Answer, Field};

/// The choices, the fields and the check.
fn answers(choices: [usize; 3], texts: [&str; 3], inside: bool) -> Answers {
    let choices = choices.into_iter().map(Answer::At);
    let texts = texts.into_iter().map(|text| Answer::Text(text.into()));
    Answers(choices.chain(texts).chain([Answer::On(inside)]).collect())
}

fn number(number: &str, inside: bool) -> Answers {
    answers([0; 3], [number, "", ""], inside)
}

fn set(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn mode(path: &Path) -> u32 {
    path.symlink_metadata().unwrap().mode() & 0o7777
}

fn is_root() -> bool {
    rustix::process::geteuid().is_root()
}

/// Presses "Change", and returns the message at the end.
fn change(context: &Context, answers: &Answers) -> String {
    match follow(press(start(context), answers)) {
        Next::Done(text) => text,
        Next::Ask(form) => form.text,
        Next::Again(text) => text,
        _ => panic!("another answer was expected"),
    }
}

/// A folder with a file, a program, a folder inside and links that lead out of it.
fn make_tree(root: &Path, outside: &Path) {
    std::fs::create_dir_all(root.join("sub")).unwrap();
    for (name, mode) in [("file", 0o600), ("program", 0o700), ("sub/file", 0o4640)] {
        std::fs::write(root.join(name), "").unwrap();
        set(&root.join(name), mode);
    }
    std::fs::create_dir(outside).unwrap();
    std::fs::write(outside.join("file"), "").unwrap();
    set(&outside.join("file"), 0o600);
    set(outside, 0o700);
    symlink(outside, root.join("sub/folder link")).unwrap();
    symlink(outside.join("file"), root.join("link")).unwrap();
    for folder in ["sub", ""] {
        set(&root.join(folder), 0o700);
    }
}

fn read_tree(root: &Path) -> [u32; 5] {
    ["", "sub", "file", "program", "sub/file"].map(|name| mode(&root.join(name)))
}

/// Scenario: Permissions with the choices
/// Scenario: Folders with the choices
#[test]
fn choices() {
    let files = Files::new();
    let (file, folder) = (files.path("from/a.txt"), files.path("from/folder"));
    set(&file, 0o751);
    set(&folder, 0o700);
    let context = files.context("from", "to", &["a.txt"]);
    // The second choice is "read", after "as it is" and "nothing".
    assert_eq!(change(&context, &answers([0, 0, 2], [""; 3], false)), "Changed 1 item.");
    assert_eq!(mode(&file), 0o754);
    change(&context, &answers([5, 1, 4], [""; 3], false));
    assert_eq!(mode(&file), 0o705);
    let context = files.context("from", "to", &["folder"]);
    change(&context, &answers([0, 2, 3], [""; 3], false));
    assert_eq!(mode(&folder), 0o757);
}

/// Scenario: Permissions with a number
/// Scenario: A number that is not possible
#[test]
fn numbers() {
    let files = Files::new();
    let context = files.context("from", "to", &["a.txt", "b.txt", "folder"]);
    change(&context, &answers([1, 1, 5], [" 640 ", "", ""], false));
    for name in ["a.txt", "b.txt", "folder"] {
        assert_eq!(mode(&files.path("from").join(name)), 0o640, "{name}");
    }
    for bad in ["68", "rw", "888", "64", "+64", "00644", "６４４"] {
        let next = press(start(&context), &number(bad, false));
        assert!(matches!(next, Next::Again(text) if text.contains("digits")), "{bad}");
    }
    assert!(matches!(press(start(&context), &number("", true)), Next::Again(_)));
    assert_eq!(mode(&files.path("from/a.txt")), 0o640);
}

/// Scenario: Items with different permissions
#[test]
fn different() {
    let files = Files::new();
    set(&files.path("from/a.txt"), 0o640);
    set(&files.path("from/b.txt"), 0o604);
    let context = files.context("from", "to", &["a.txt", "b.txt"]);
    let Next::Ask(form) = follow(start(&context)) else { panic!("a form was expected") };
    let shown = form.fields.iter().map(|field| match field {
        Field::Choice { values, .. } => values[0].clone(),
        Field::Text { hint, value, .. } => format!("{value}{hint}"),
        _ => "check".into(),
    });
    let shown: Vec<_> = shown.collect();
    let expected = ["as it is: read and write", "as it is: different", "as it is: different"];
    assert_eq!(shown[..3], expected);
    assert_eq!(shown[3], "now different");
    assert_eq!(shown.len(), INSIDE);
    change(&context, &answers([2, 0, 0], [""; 3], false));
    assert_eq!(mode(&files.path("from/a.txt")), 0o440);
    assert_eq!(mode(&files.path("from/b.txt")), 0o404);
}

/// Scenario: Special bits
#[test]
fn special_bits() {
    let files = Files::new();
    let (file, folder) = (files.path("from/a.txt"), files.path("from/folder"));
    set(&file, 0o4755);
    set(&folder, 0o3777);
    let context = files.context("from", "to", &["a.txt", "folder"]);
    change(&context, &number("750", false));
    assert_eq!((mode(&file), mode(&folder)), (0o4750, 0o3750));
    change(&context, &number("0750", false));
    assert_eq!((mode(&file), mode(&folder)), (0o750, 0o750));
    std::fs::write(folder.join("inside"), "").unwrap();
    set(&folder.join("inside"), 0o644);
    change(&files.context("from", "to", &["folder"]), &number("2775", true));
    assert_eq!((mode(&folder), mode(&folder.join("inside"))), (0o2775, 0o664));
}

/// Scenario: Permissions of everything inside
/// Scenario: Links inside a folder
/// Scenario: Taking away the own permission
#[test]
fn inside() {
    let files = Files::new();
    let (root, outside) = (files.path("from/tree"), files.path("outside"));
    make_tree(&root, &outside);
    let context = files.context("from", "to", &["tree"]);
    let text = change(&context, &number("644", true));
    assert_eq!(text, "Changed 5 items. Links stay as they are: 2.");
    assert_eq!(read_tree(&root), [0o755, 0o755, 0o644, 0o755, 0o4644]);
    change(&context, &answers([3, 2, 1], [""; 3], true));
    assert_eq!(read_tree(&root), [0o750, 0o750, 0o640, 0o750, 0o4640]);
    change(&context, &answers([1, 0, 0], [""; 3], true));
    let root_mode = mode(&root);
    for folder in [&root, &root.join("sub")] {
        if !is_root() {
            set(folder, 0o700);
        }
    }
    assert_eq!((root_mode, read_tree(&root)[2..].to_vec()), (0o050, vec![0o040, 0o050, 0o4040]));
    assert_eq!((mode(&outside), mode(&outside.join("file"))), (0o700, 0o600));
    // A selected link stays as well.
    symlink(&outside, files.path("from/link")).unwrap();
    let next = follow(start(&files.context("from", "to", &["link"])));
    assert!(matches!(next, Next::Note(text) if text.contains("link has no permissions")));
}

/// An item that is swapped for a link after it was opened does not lead to another one.
#[test]
fn swapped_items() {
    let files = Files::new();
    let (file, outside) = (files.path("from/a.txt"), files.path("outside"));
    std::fs::write(&outside, "").unwrap();
    set(&outside, 0o600);
    let item = open(&Place::local(""), &file).unwrap();
    std::fs::rename(&file, files.path("from/moved")).unwrap();
    symlink(&outside, &file).unwrap();
    item.set_mode(0o640).unwrap();
    assert_eq!((mode(&outside), mode(&files.path("from/moved"))), (0o600, 0o640));
    let folder = open(&Place::local(""), &files.path("from")).unwrap();
    assert_eq!(folder.open("a.txt".as_ref()).unwrap().read().unwrap().kind, Kind::Link);
}

/// Scenario: Stopping a change of permissions
#[test]
fn stopping() {
    let files = Files::new();
    let context = files.context("from", "to", &["a.txt"]);
    let Next::Work(work) = press(start(&context), &number("600", false)) else { panic!() };
    assert!(work.keeps_partial);
    let watch = Watch::default();
    watch.stop();
    let next = (work.run)(&watch);
    assert!(matches!(next, Next::Done(text) if text == "Stopped. Changed 0 items."));
}

/// Scenario: Another owner
#[test]
fn owner() {
    let files = Files::new();
    let file = files.path("from/a.txt");
    set(&file, 0o640);
    let context = files.context("from", "to", &["a.txt"]);
    let owner = |user, group| change(&context, &answers([0; 3], ["", user, group], false));
    if !is_root() {
        assert!(owner("0", "").contains("1 failed. a.txt: only root can change the owner."));
        return;
    }
    assert_eq!(owner("daemon", ""), "Changed 1 item.");
    let read = || file.metadata().map(|meta| (meta.uid(), meta.gid(), mode(&file))).unwrap();
    assert_eq!(read(), (1, 0, 0o640));
    owner("", "12345");
    assert_eq!(read(), (1, 12345, 0o640));
    let (title, _) = read_form(start(&context));
    assert_eq!(title, "Permissions of a.txt");
    // The system takes setuid away, and only four digits set it again.
    set(&file, 0o4755);
    owner("nobody", "");
    assert_eq!(read().2, 0o755);
    change(&context, &answers([0; 3], ["4755", "0", "0"], false));
    assert_eq!(read(), (0, 0, 0o4755));
}

/// Scenario: Nobody has this name
#[test]
fn unknown_name() {
    let files = Files::new();
    let before = mode(&files.path("from/a.txt"));
    let context = files.context("from", "to", &["a.txt"]);
    for (texts, reason) in [
        (["600", "no such user", ""], "There is no user “no such user”. Nothing was changed."),
        (["600", "", "-h"], "There is no group “-h”. Nothing was changed."),
        (["600", "4294967295", ""], "There is no user “4294967295”. Nothing was changed."),
    ] {
        let wrong = answers([0, 2, 0], texts, false);
        let next = follow(press(start(&context), &wrong));
        let Next::Ask(form) = &next else { panic!("the form was expected") };
        assert_eq!(form.text, reason);
        assert_eq!(read_form(next).1.0, wrong.0[..INSIDE]);
    }
    assert_eq!(mode(&files.path("from/a.txt")), before);
}

#[test]
fn lines_of_users() {
    let text = "# nothing\nroot:x:0:0:root:/root:/bin/sh\nbad\u{1b}[2J:x:5:5\nanna:x:1000:1000";
    assert_eq!(find_line(text, "anna"), Some(("anna".into(), 1000)));
    assert_eq!(find_line(text, "0"), Some(("root".into(), 0)));
    assert_eq!(
        (find_line(text, "5"), find_line(text, "x"), find_line(text, "")),
        (None, None, None)
    );
}

/// Scenario: Some items cannot be changed
#[test]
fn failures() {
    let files = Files::new();
    let mut context = files.context("from", "to", &["a.txt", "b.txt"]);
    // Not even root can change this one.
    context.here.selected.insert(0, "/proc/sys/kernel/ostype".into());
    context.here.selected.insert(0, files.path("from/gone"));
    let text = change(&context, &number("600", false));
    assert_eq!(text, "Changed 2 items. 2 failed. gone: the item does not exist.");
    assert_eq!(mode(&files.path("from/b.txt")), 0o600);
    context.here.selected.remove(0);
    let text = change(&context, &number("640", false));
    let reason = "ostype: only root and its owner can change the permissions.";
    assert_eq!(text, format!("Changed 2 items. 1 failed. {reason}"));
}

/// Scenario: Permissions on a server
#[test]
fn server() {
    let server = Server::start();
    let (root, outside) = (server.path("home/tree"), server.path("outside"));
    make_tree(&root, &outside);
    let connection = server.open();
    let mut context = Files::new().context("from", "to", &[]);
    context.here.place = Place::on(&connection, server.there("home"));
    context.here.selected = vec![server.there("home/tree")];
    let text = change(&context, &number("644", true));
    assert_eq!(text, "Changed 5 items. Links stay as they are: 2.");
    assert_eq!(read_tree(&root), [0o755, 0o755, 0o644, 0o755, 0o4644]);
    change(&context, &number("2750", false));
    assert_eq!(read_tree(&root), [0o2750, 0o755, 0o644, 0o755, 0o4644]);
    if is_root() {
        let user = answers([0, 0, 1], ["", "daemon", ""], true);
        assert_eq!(change(&context, &user), "Changed 5 items. Links stay as they are: 2.");
        assert_eq!(read_tree(&root), [0o2750, 0o750, 0o640, 0o750, 0o640]);
        for name in ["", "sub/file"] {
            let meta = root.join(name).metadata().unwrap();
            assert_eq!((meta.uid(), meta.gid()), (1, 0));
        }
        let Next::Ask(form) = follow(start(&context)) else { panic!("a form was expected") };
        let Field::Text { hint, .. } = &form.fields[OWNER] else { panic!("a text was expected") };
        assert_eq!(hint, "now daemon");
        chown(&root, Some(0), Some(0)).unwrap();
    }
    assert!(change(&context, &answers([0; 3], ["", "nobody here", ""], false)).contains("no user"));
    assert_eq!((mode(&outside), mode(&outside.join("file"))), (0o700, 0o600));
    connection.close();
    let next = follow(start(&context));
    assert!(matches!(next, Next::Note(text) if text.contains("connection was lost")));
}
