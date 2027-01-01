//! Choosing items by a pattern.

use std::collections::HashSet;
use std::ffi::OsString;

use super::{Context, Form, Next, View};
use crate::ask::Look;
use crate::format;
use crate::pattern::Pattern;

const NO_PATTERN: &str = "Write a pattern, for example *.jpg.";

impl View {
    /// The names of the marked items. The cursor alone marks nothing.
    fn marks(&self) -> HashSet<OsString> {
        let marked = self.selected.iter().filter(|_| self.marked);
        marked.filter_map(|path| path.file_name()).map(Into::into).collect()
    }
}

fn mark(names: HashSet<OsString>) -> Next {
    let note = match names.len() {
        0 => "Nothing is selected.".into(),
        count => format!("{} selected.", format::items(count)),
    };
    Next::Mark { here: names, other: None, note }
}

pub fn start_marking(context: &Context, mark_them: bool) -> Next {
    let word = if mark_them { "Select" } else { "Unselect" };
    let text = "For example *.jpg or *.jpg *.png. A ? stands for one letter.";
    let view = context.here.clone();
    let form = Form::new(&format!("{word} by a pattern"), text)
        .text("Names", "*", "*.jpg")
        .check("Also folders", false)
        .button(word, Look::Main, move |answers| {
            let pattern = Pattern::new(answers.text(0));
            if pattern.is_empty() {
                return Next::Again(NO_PATTERN.into());
            }
            let mut names = view.marks();
            let entries = view.entries.iter().filter(|e| !e.folder || answers.is_on(1));
            for entry in entries.filter(|entry| pattern.fits(&entry.shown)) {
                if mark_them {
                    names.insert(entry.name.clone());
                } else {
                    names.remove(&entry.name);
                }
            }
            mark(names)
        });
    Next::Ask(form)
}

/// Folders take part only if one of them is marked already.
pub fn invert(context: &Context) -> Next {
    let view = &context.here;
    let old = view.marks();
    let is_marked = |name| old.contains(name);
    let with_folders = view.entries.iter().any(|entry| entry.folder && is_marked(&entry.name));
    let entries = view.entries.iter().filter(|entry| !entry.folder || with_folders);
    mark(entries.map(|entry| &entry.name).filter(|name| !is_marked(name)).cloned().collect())
}

pub fn start_filter(context: &Context) -> Next {
    let text = "Folders are always shown. Leave the field empty to show all files.";
    let form = Form::new("Show only some files", text)
        .text("Names", &context.here.filter, "*.jpg")
        .button("Show", Look::Main, |answers| {
            let text = answers.text(0).trim();
            // Signs that are no pattern would hide every file.
            let is_empty = Pattern::new(text).is_empty();
            Next::Filter(if is_empty { String::new() } else { text.into() })
        });
    Next::Ask(form)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::super::testing::{context, press};
    use super::super::{Answer, Answers};
    use super::*;

    /// The names that are marked afterwards, in order.
    fn read_marks(next: Next) -> (Vec<String>, String) {
        let Next::Mark { here, other: None, note } = next else { panic!("no marks") };
        let mut names: Vec<_> = here.iter().map(|name| name.to_str().unwrap().into()).collect();
        names.sort();
        (names, note)
    }

    fn answer(pattern: &str, folders: bool) -> Answers {
        Answers(vec![Answer::Text(pattern.into()), Answer::On(folders)])
    }

    fn use_pattern(context: &Context, mark: bool, pattern: &str, folders: bool) -> Vec<String> {
        read_marks(press(start_marking(context, mark), &answer(pattern, folders))).0
    }

    /// Scenario: Select by a pattern
    /// Scenario: Unselect by a pattern
    #[test]
    fn patterns() {
        let names = ["a.jpg", "B.JPG", "c.txt", "old.jpg/"];
        let here = context(&names, &["c.txt"]);
        assert_eq!(use_pattern(&here, true, "*.jpg", false), ["B.JPG", "a.jpg", "c.txt"]);
        let all = ["B.JPG", "a.jpg", "c.txt", "old.jpg"];
        assert_eq!(use_pattern(&here, true, "*.jpg", true), all);

        let here = context(&names, &["a.jpg", "c.txt", "old.jpg"]);
        assert_eq!(use_pattern(&here, false, "*.jpg", false), ["c.txt", "old.jpg"]);
        assert_eq!(use_pattern(&here, false, "*.jpg", true), ["c.txt"]);
        let next = press(start_marking(&here, false), &answer("*", true));
        assert_eq!(read_marks(next).1, "Nothing is selected.");
        let next = press(start_marking(&here, true), &answer("z", true));
        assert_eq!(read_marks(next).1, "3 items selected.");
    }

    /// Scenario: Only the cursor is on an item
    #[test]
    fn cursor() {
        let mut here = context(&["a.jpg", "c.txt"], &["c.txt"]);
        here.here.marked = false;
        assert_eq!(use_pattern(&here, true, "*.jpg", false), ["a.jpg"]);
        assert_eq!(read_marks(invert(&here)).0, ["a.jpg", "c.txt"]);
    }

    /// Scenario: No pattern
    #[test]
    fn no_pattern() {
        for text in ["", " ", "\""] {
            let next = press(start_marking(&context(&["a"], &[]), true), &answer(text, false));
            assert!(matches!(next, Next::Again(reason) if reason == NO_PATTERN), "{text}");
            let next = press(start_filter(&context(&["a"], &[])), &answer(text, false));
            assert!(matches!(next, Next::Filter(filter) if filter.is_empty()), "{text}");
        }
    }

    /// Scenario: Invert only files
    /// Scenario: Invert folders too
    #[test]
    fn inverting() {
        let names = ["a", "b", "c", "one/", "two/"];
        let inverted = |marks: &[&str]| read_marks(invert(&context(&names, marks))).0;
        assert_eq!(inverted(&["a"]), ["b", "c"]);
        assert_eq!(inverted(&[]), ["a", "b", "c"]);
        assert_eq!(inverted(&["a", "one"]), ["b", "c", "two"]);
    }
}
