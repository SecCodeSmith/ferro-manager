#![allow(clippy::unwrap_used)]

use super::*;
use crate::tools::Answer;
use crate::tools::testing::{Files, follow, press, read_form};

fn note(next: Next) -> String {
    match next {
        Next::Note(text) | Next::Again(text) | Next::Done(text) => text,
        Next::Ask(form) => panic!("{}", form.text),
        _ => panic!("another answer was expected"),
    }
}

/// Scenario: A free name for a link
#[test]
fn free_names() {
    let used = ["a", "a link", "b"].map(OsString::from).into();
    let free = |name: &str| find_free_name(name.as_ref(), &used);
    assert_eq!((free("a"), free("b"), free("c")), ("a link 2".into(), "b link".into(), "c".into()));
    let files = Files::new();
    let context = files.context("from", "from", &["a.txt"]);
    let (title, answers) = read_form(start(&context));
    assert!(title.starts_with("Create a link to a.txt in "), "{title}");
    assert_eq!(answers.text(NAME), "a.txt link");
}

/// Scenario: A relative link
#[test]
fn ways() {
    let way = |from, to| find_way(Path::new(from), Path::new(to));
    assert_eq!(way("/a/b", "/a/c/d"), Some("../c/d".into()));
    assert_eq!(way("/a", "/a/c"), Some("c".into()));
    assert_eq!(way("/", "/a"), Some("a".into()));
    assert_eq!(way("/a/b", "/a"), Some("..".into()));
}

/// Scenario: A link between two computers
/// Scenario: The name of the link is in use
/// Scenario: A hard link
#[test]
fn questions() {
    let files = Files::new();
    let context = files.context("from", "to", &["a.txt"]);
    let set = |name: &str, kind| answers(name, false, kind);
    assert!(note(press(start(&context), &set("", 0))).contains("cannot be a name"));
    assert!(note(press(start(&context), &set("a/b", 0))).contains("cannot be a name"));
    files.write("to/a.txt", "other");
    let context = files.context("from", "to", &["a.txt"]);
    assert_eq!(note(press(start(&context), &set("a.txt", 1))), IN_USE);
    // The panel does not show this one.
    files.write("to/.hidden", "other");
    let (_, again) = read_form(follow(press(start(&context), &set(".hidden", 1))));
    assert_eq!((again.text(NAME), again.chosen(KIND)), (".hidden", 1));
    assert_eq!(files.read("to/.hidden"), "other");

    assert_eq!(note(follow(press(start(&context), &set("hard", 1)))), "Created the link hard.");
    files.write("from/a.txt", "new");
    assert_eq!(files.read("to/hard"), "new");
    assert!(!files.path("to/hard").is_symlink());
    let Next::Ask(form) = start(&files.context("from", "to", &["folder"])) else { panic!() };
    assert_eq!(form.fields.len(), KIND);
    assert!(note(start(&files.context("from", "to", &["folder", "a.txt"]))).contains("one item"));
}

fn answers(name: &str, relative: bool, kind: usize) -> Answers {
    Answers(vec![Answer::Text(name.into()), Answer::On(relative), Answer::At(kind)])
}

/// Scenario: A symbolic link
/// Scenario: A relative link
#[cfg(unix)]
#[test]
fn symbolic() {
    let files = Files::new();
    for name in ["a.txt", "folder"] {
        let context = files.context("from", "to", &[name]);
        note(follow(press(start(&context), &answers(name, false, 0))));
        let link = files.path("to").join(name);
        assert_eq!(std::fs::read_link(link).unwrap(), files.path("from").join(name));
    }
    // The panel shows the folder through a link that is deeper than the real one.
    std::os::unix::fs::symlink(files.path("to"), files.path("from/folder/way")).unwrap();
    let context = files.context("from", "from/folder/way", &["a.txt"]);
    note(follow(press(start(&context), &answers("relative", true, 0))));
    let link = files.path("to/relative");
    assert_eq!(std::fs::read_link(&link).unwrap(), Path::new("../from/a.txt"));
    assert_eq!(std::fs::read_to_string(link).unwrap(), "a");
}

/// Scenario: No permission for links
#[test]
fn reasons() {
    let reason = |kind: ErrorKind| explain(read_reason(kind.into()));
    assert!(reason(ErrorKind::PermissionDenied).contains("You have no permission"));
    assert!(reason(ErrorKind::CrossesDevices).contains("same disk"));
    let files = Files::new();
    let context = files.context("from", "to", &["a.txt"]);
    std::fs::remove_dir(files.path("to")).unwrap();
    // The form comes back with the reason.
    let next = follow(press(start(&context), &answers("link", false, 0)));
    let Next::Ask(form) = next else { panic!("the form was expected") };
    assert!(form.text.contains("not there any more"), "{}", form.text);
}

/// Scenario: A link on a server
#[cfg(unix)]
#[test]
fn server() {
    let server = crate::tools::testing::server::Server::start();
    for name in ["home/from", "home/to", "home/to/deep"] {
        std::fs::create_dir(server.path(name)).unwrap();
    }
    std::fs::write(server.path("home/from/a.txt"), "a").unwrap();
    std::fs::write(server.path("home/to/used"), "used").unwrap();
    std::os::unix::fs::symlink("to/deep", server.path("home/way")).unwrap();
    let connection = server.open();
    let files = Files::new();
    let mut context = files.context("from", "to", &["a.txt"]);
    context.here.place = Place::on(&connection, server.there("home/from"));
    context.here.selected = vec![server.there("home/from/a.txt")];
    assert!(note(start(&context)).contains("only on one computer"));

    context.other.place = context.here.place.with_path(server.there("home/way"));
    for (relative, target) in
        [(false, server.there("home/from/a.txt")), (true, "../../from/a.txt".into())]
    {
        let name = format!("link {relative}");
        note(follow(press(start(&context), &answers(&name, relative, 0))));
        let link = server.path("home/to/deep").join(name);
        assert_eq!(std::fs::read_link(&link).unwrap(), target);
        assert_eq!(std::fs::read_to_string(link).unwrap(), "a");
    }
    context.other.place = context.here.place.with_path(server.there("home/to"));
    let Next::Ask(form) = follow(press(start(&context), &answers("used", false, 0))) else {
        panic!("the form was expected")
    };
    assert_eq!((form.text.as_str(), form.fields.len()), (IN_USE, KIND));
    assert_eq!(std::fs::read_to_string(server.path("home/to/used")).unwrap(), "used");

    // Not even root can create something here.
    context.other.place = context.here.place.with_path("/proc/sys");
    for name in ["a", "b", "c", "d", "e", "f", "g", "h"] {
        let Next::Ask(form) = follow(press(start(&context), &answers(name, false, 0))) else {
            panic!("the form was expected")
        };
        assert!(form.text.contains("maybe because you have no permission"), "{}", form.text);
    }
    assert!(!connection.is_lost());
}
