//! New names for several items at once.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::sync::Arc;

use ferro_core::{Error, Request, order_renames};
use ferro_remote::{Connection, Place};

use super::{Answers, Context, Form, Next, Watch, Work};
use crate::ask::Look;
use crate::format;
use crate::list::read_folder;

const HINT: &str = "* is the old name without its ending, and # is a number. ## gives 01, 02 and \
                    so on. The ending stays, unless you write another one: *.jpeg";

/// The old and the new names of items in one folder.
type Names = Vec<(OsString, OsString)>;

/// A selected item.
struct Item {
    name: String,
    folder: bool,
}

struct Selection {
    place: Place,
    items: Vec<Item>,
    /// The names that the panel shows.
    shown: Vec<OsString>,
    /// The panel leaves some files out because of its filter.
    is_filtered: bool,
    /// The panel leaves out names with a dot at the start.
    hides_dots: bool,
}

/// What the person wrote.
#[derive(Clone)]
struct Wish {
    pattern: String,
    replace: String,
    with: String,
}

pub fn start(context: &Context) -> Next {
    let view = &context.here;
    let selected: HashSet<_> = view.selected.iter().filter_map(|path| path.file_name()).collect();
    let mut items = Vec::with_capacity(selected.len());
    for entry in view.entries.iter().filter(|entry| selected.contains(entry.name.as_os_str())) {
        let Some(name) = entry.name.to_str() else {
            let reason = "has unknown characters. Rename it alone first.";
            return Next::Note(format!("The name {} {reason}", entry.shown));
        };
        items.push(Item { name: name.into(), folder: entry.folder });
    }
    if items.is_empty() {
        return Next::Note("Select the items first.".into());
    }
    let selection = Selection {
        place: view.place.clone(),
        items,
        shown: view.entries.iter().map(|entry| entry.name.clone()).collect(),
        is_filtered: !view.filter.is_empty(),
        hides_dots: !context.options.hidden_files,
    };
    let wish = Wish { pattern: "*".into(), replace: String::new(), with: String::new() };
    Next::Ask(ask_for_pattern(&Arc::new(selection), &wish, None))
}

/// The first form. `reason` says what was wrong with the names before.
fn ask_for_pattern(selection: &Arc<Selection>, wish: &Wish, reason: Option<&str>) -> Form {
    let text = reason.map_or(HINT.into(), |reason| format!("{reason} {HINT}"));
    let selection = Arc::clone(selection);
    Form::new(&format!("Rename {}", format::items(selection.items.len())), &text)
        .text("New names", &wish.pattern, "Holiday ##")
        .text("Replace", &wish.replace, "a text in the old names")
        .text("With", &wish.with, "")
        .button("Preview", Look::Main, move |answers| check(&selection, answers))
}

fn check(selection: &Arc<Selection>, answers: &Answers) -> Next {
    let text = |index| answers.text(index).to_string();
    let wish = Wish { pattern: text(0), replace: text(1), with: text(2) };
    if wish.pattern.is_empty() {
        return Next::Again("Write the new names first. * is the old name.".into());
    }
    let names = make_names(&selection.items, &wish);
    let names = match put_in_order(names, &selection.shown) {
        Ok(names) if names.is_empty() => return Next::Note("No name would change.".into()),
        Ok(names) => names,
        Err(reason) => return Next::Again(reason),
    };
    let starts_with_dot = |(_, new): &(_, OsString)| new.as_encoded_bytes().starts_with(b".");
    if selection.is_filtered || selection.hides_dots && names.iter().any(starts_with_dot) {
        return check_all_items(selection, wish, names);
    }
    Next::Ask(preview(selection, wish, names))
}

/// Looks also at the items that the panel does not show.
fn check_all_items(selection: &Arc<Selection>, wish: Wish, names: Names) -> Next {
    let selection = Arc::clone(selection);
    Next::Work(Work::new("Checking the names", move |_| {
        let content = match read_folder(&selection.place, true) {
            Ok(content) => content,
            Err(reason) => return Next::Note(reason),
        };
        let there: Vec<_> = content.entries.into_iter().map(|entry| entry.name).collect();
        Next::Ask(match put_in_order(names, &there) {
            Ok(names) => preview(&selection, wish, names),
            Err(reason) => ask_for_pattern(&selection, &wish, Some(&reason)),
        })
    }))
}

/// Leaves out items that keep their name, and sorts the others so that no name is in the way.
fn put_in_order(mut names: Names, there: &[OsString]) -> Result<Names, String> {
    let order = order_renames(&names, &mut there.iter().map(OsString::as_os_str));
    let order = order.map_err(|e| format::sentence(&e.to_string()))?;
    Ok(order.into_iter().map(|index| std::mem::take(&mut names[index])).collect())
}

fn preview(selection: &Arc<Selection>, wish: Wish, names: Names) -> Form {
    let mut text = Vec::new();
    if let kept @ 1.. = selection.items.len() - names.len() {
        text.push(format!("Not changed: {}.", format::items(kept)));
    }
    if !selection.place.is_local() {
        text.push("On a server this cannot be undone.".into());
    }
    // The order of the panel is easier to read than the order of the work.
    let new_names: HashMap<_, _> =
        names.iter().map(|(old, new)| (old.as_os_str(), new.to_string_lossy())).collect();
    let row = |item: &Item| {
        let new = new_names.get(OsStr::new(&item.name))?;
        Some((item.name.clone(), format!("→ {new}")))
    };
    let rows = selection.items.iter().filter_map(row).collect();
    let (back, place) = (Arc::clone(selection), selection.place.clone());
    Form::new(&format!("Rename {}?", format::items(names.len())), &text.join(" "))
        .facts(rows)
        .button("Back", Look::Plain, move |_| Next::Ask(ask_for_pattern(&back, &wish, None)))
        .button("Rename", Look::Main, move |_| rename(&place, names.clone()))
}

fn rename(place: &Place, mut names: Names) -> Next {
    let folder = place.path.clone();
    if let Some(server) = place.server.clone() {
        let (title, place) = (format!("Renaming on {}", server.profile().name), place.clone());
        let work = Work::new(&title, move |watch| rename_on_server(&server, place, &names, watch));
        return Next::Work(work.until_stopped());
    }
    let sources: Vec<PathBuf> = names.iter().map(|(old, _)| folder.join(old)).collect();
    let request = match (sources.as_slice(), names.pop()) {
        ([source], Some((_, name))) => Request::Rename { source: source.clone(), name },
        (_, last) => {
            names.extend(last);
            Request::RenameMany { folder, names }
        }
    };
    Next::Run(request, sources)
}

fn rename_on_server(server: &Arc<Connection>, folder: Place, names: &Names, watch: &Watch) -> Next {
    let (mut done, mut problem) = (HashSet::new(), None);
    for (index, (old, new)) in names.iter().enumerate() {
        if watch.is_stopped() {
            problem = problem.or(Some("You stopped it.".into()));
            break;
        }
        watch.say(format!("{index} of {}", format::items(names.len())));
        match server.rename_item(&folder.path.join(old), new) {
            Ok(_) => {
                done.insert(new.clone());
            }
            Err(e) => problem = problem.or(Some(describe_problem(old, &e))),
        }
        if server.is_lost() {
            break;
        }
    }
    let (all, place) = (format::items(names.len()), &server.profile().name);
    let note = match problem {
        None => format!("Renamed {all} on {place}."),
        Some(problem) => format!("Renamed {} of {all} on {place}. {problem}", done.len()),
    };
    Next::Renamed { folder, names: done, note }
}

fn describe_problem(old: &OsStr, error: &Error) -> String {
    let reason = match error {
        Error::Path { reason, .. } => reason.to_string(),
        other => other.to_string(),
    };
    format!("{}: {reason}.", old.to_string_lossy())
}

// ----- The pattern -----

fn make_names(items: &[Item], wish: &Wish) -> Names {
    let new_name = |(index, item): (usize, &Item)| {
        let (stem, ending) = if item.folder { (&*item.name, "") } else { split_ending(&item.name) };
        // The ending stays, or a replaced "x" would also change every ".txt".
        let stem = match wish.replace.as_str() {
            "" => stem.into(),
            text => stem.replace(text, &wish.with),
        };
        let new = use_pattern(&wish.pattern, &stem, ending, index + 1);
        (item.name.clone().into(), new.into())
    };
    items.iter().enumerate().map(new_name).collect()
}

/// `a.tar.gz` has the ending `.tar.gz`, and `.profile` has none.
fn split_ending(name: &str) -> (&str, &str) {
    let dot = name.rfind('.').filter(|dot| *dot > 0 && !name[*dot..].contains(' '));
    let Some(dot) = dot else { return (name, "") };
    let before_tar = name[..dot].strip_suffix(".tar").filter(|stem| !stem.is_empty());
    name.split_at(before_tar.map_or(dot, str::len))
}

fn use_pattern(pattern: &str, stem: &str, ending: &str, number: usize) -> String {
    let (mut name, mut signs) = (String::new(), pattern.chars().peekable());
    while let Some(sign) = signs.next() {
        match sign {
            '*' => name.push_str(stem),
            '#' => {
                let digits = number.to_string();
                let mut width = 1;
                while signs.next_if_eq(&'#').is_some() {
                    width += 1;
                    if width > digits.len() {
                        name.push('0');
                    }
                }
                name.push_str(&digits);
            }
            other => name.push(other),
        }
    }
    let has_ending = pattern.rsplit(['*', '#']).next().is_some_and(|rest| rest.contains('.'));
    if !has_ending {
        name.push_str(ending);
    }
    name
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::options::Options;
    use crate::tools::{Answer, Field, View};

    fn use_on(pattern: &str, name: &str, number: usize) -> String {
        let (stem, ending) = split_ending(name);
        use_pattern(pattern, stem, ending, number)
    }

    /// Scenario: Numbered names
    #[test]
    fn numbered_names() {
        assert_eq!(use_on("Holiday ##", "b.jpg", 1), "Holiday 01.jpg");
        assert_eq!(use_on("Holiday ##", "c.tar.gz", 2), "Holiday 02.tar.gz");
        assert_eq!(use_on("#-##-###", "a", 12), "12-12-012");
        assert_eq!(use_on("##", "a", 123), "123");
        assert_eq!(use_on("# *", "C# *.txt", 7), "7 C# *.txt");
    }

    /// Scenario: Another ending for all
    #[test]
    fn endings() {
        assert_eq!(use_on("*.jpeg", "a.jpg", 1), "a.jpeg");
        assert_eq!(use_on("v1.2 *", "a.jpg", 1), "v1.2 a.jpg");
        assert_eq!(use_on("* old", ".profile", 1), ".profile old");
        assert_eq!(use_on("* old", "Dr. No", 1), "Dr. No old");
        assert_eq!(use_on("* old", ".tar.gz", 1), ".tar old.gz");
    }

    /// Scenario: Replace a text in the names
    #[test]
    fn replaced_text() {
        let items = |names: &[(&str, bool)]| -> Vec<Item> {
            names
                .iter()
                .map(|(name, folder)| Item { name: (*name).into(), folder: *folder })
                .collect()
        };
        let wish = |pattern: &str, replace: &str, with: &str| Wish {
            pattern: pattern.into(),
            replace: replace.into(),
            with: with.into(),
        };
        let new = |names: &[(&str, bool)], wish| -> Vec<String> {
            let names = make_names(&items(names), &wish);
            names.into_iter().map(|(_, new)| new.into_string().unwrap()).collect()
        };
        let names = [("IMG_1_a.jpeg", false), ("IMG_2.x", true)];
        assert_eq!(new(&names, wish("*", "_", " ")), ["IMG 1 a.jpeg", "IMG 2.x"]);
        assert_eq!(new(&names, wish("* #", "IMG_", "")), ["1_a 1.jpeg", "2.x 2"]);
        assert_eq!(new(&names, wish("*", "e", "")), ["IMG_1_a.jpeg", "IMG_2.x"]);
        assert_eq!(new(&names, wish("*", "IMG", "#*")), ["#*_1_a.jpeg", "#*_2.x"]);
    }

    /// The form for the marked items of a folder with `a.txt`, `b.txt`, `c.txt` and `.hidden`.
    fn form(marked: &[&str], filter: &str) -> (tempfile::TempDir, Form) {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.txt", "b.txt", "c.txt", ".hidden"] {
            std::fs::write(dir.path().join(name), name).unwrap();
        }
        let place = Place::local(dir.path());
        let mut entries = read_folder(&place, false).ok().unwrap().entries;
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        entries.retain(|entry| filter.is_empty() || marked.contains(&entry.shown.as_str()));
        let selected = marked.iter().map(|name| dir.path().join(name)).collect();
        let here = View { place, entries, selected, marked: true, filter: filter.into() };
        let state = dir.path().into();
        let context = Context { other: here.clone(), here, options: Options::default(), state };
        let Next::Ask(form) = start(&context) else { panic!("no form") };
        (dir, form)
    }

    fn press(form: &Form, button: &str, texts: [&str; 3]) -> Next {
        let answers = Answers(texts.map(|text| Answer::Text(text.into())).into());
        (form.buttons.iter().find(|shown| shown.name == button).unwrap().call)(&answers)
    }

    /// Scenario: Names are shown first
    #[test]
    fn names_are_shown_first() {
        let (dir, first) = form(&["a.txt", "b.txt", "c.txt"], "");
        let Next::Ask(preview) = press(&first, "Preview", ["*", "a", "d"]) else { panic!() };
        assert_eq!(
            (preview.title.as_str(), preview.text.as_str()),
            ("Rename 1 item?", "Not changed: 2 items.")
        );
        let Next::Ask(preview) = press(&first, "Preview", ["x #", "", ""]) else { panic!() };
        let Field::Facts { rows } = &preview.fields[0] else { panic!() };
        assert_eq!(rows[1], ("b.txt".into(), "→ x 2.txt".into()));
        let Next::Ask(again) = press(&preview, "Back", [""; 3]) else { panic!() };
        assert!(matches!(&again.fields[0], Field::Text { value, .. } if value == "x #"));
        let Next::Run(request, sources) = press(&preview, "Rename", [""; 3]) else { panic!() };
        let Request::RenameMany { folder, names } = request else { panic!() };
        assert_eq!((folder.as_path(), names.len(), sources.len()), (dir.path(), 3, 3));
    }

    /// Scenario: No name changes
    #[test]
    fn no_name_changes() {
        let (_dir, form) = form(&["a.txt", "b.txt"], "");
        assert!(matches!(press(&form, "Preview", ["*", "x", "y"]), Next::Note(_)));
    }

    /// Scenario: Mistakes in the new names
    /// Scenario: Two items swap their names
    #[test]
    fn mistakes() {
        let (_dir, form) = form(&["a.txt", "b.txt"], "");
        for (texts, reason) in [
            (["", "", ""], "Write the new names first"),
            (["x", "", ""], "Two items would get the name “x.txt”."),
            (["a/*", "", ""], "cannot be a name"),
            (["*", "b", "c"], "The name “c.txt” is already in use here."),
        ] {
            let Next::Again(text) = press(&form, "Preview", texts) else { panic!("{texts:?}") };
            assert!(text.contains(reason), "{text}");
        }
        let swap = vec![("a".into(), "b".into()), ("b".into(), "a".into())];
        assert!(put_in_order(swap, &[]).unwrap_err().contains("swap their names"));
    }

    /// Scenario: Another item is not shown
    #[test]
    fn items_that_are_not_shown() {
        for (filter, texts) in [("a* b*", ["*", "b", "c"]), ("", [".hidden", ".txt", ""])] {
            let marked: &[&str] = if filter.is_empty() { &["a.txt"] } else { &["a.txt", "b.txt"] };
            let (_dir, form) = form(marked, filter);
            let Next::Work(work) = press(&form, "Preview", texts) else { panic!() };
            let Next::Ask(again) = (work.run)(&Watch::default()) else { panic!() };
            assert!(again.text.contains("is already in use here."), "{}", again.text);
            assert!(matches!(&again.fields[1], Field::Text { value, .. } if value == texts[1]));
        }
    }
}
