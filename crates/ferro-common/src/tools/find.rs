//! Finding files by name and content.

use std::fs::File;
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};

use ferro_core::Kind;
use ferro_remote::Place;

use super::tree::{Item, Walk, count};
use super::{Context, Form, Next, Watch, Work, archive};
use crate::ask::Look;
use crate::format;
use crate::pattern::Pattern;

const TITLE: &str = "Find files";
/// Nobody reads a longer list, and the desktop app would need seconds to show it.
const MOST: usize = 500;
/// How much of a file is read at once.
const BLOCK: usize = 1 << 16;

/// What the person looks for.
#[derive(Clone)]
struct Search {
    place: Place,
    name: String,
    text: String,
    hidden: bool,
    /// The panel shows hidden items.
    shows_hidden: bool,
}

struct Found {
    path: PathBuf,
    hidden: bool,
    /// The path below the start, and the size or kind.
    row: (String, String),
}

pub fn start(context: &Context) -> Next {
    let hidden = context.options.hidden_files;
    let place = context.here.place.clone();
    let (name, text) = (String::new(), String::new());
    ask(&Search { place, name, text, hidden, shows_hidden: hidden })
}

fn ask(search: &Search) -> Next {
    let text =
        format!("In {} and the folders below.", show_path(&search.place, &search.place.path));
    let form = Form::new(TITLE, &text)
        .text("Name", &search.name, "*.jpg or a part of the name")
        .text("Text inside", &search.text, "only looks into text files")
        .check("Hidden files too", search.hidden);
    let search = search.clone();
    Next::Ask(form.button("Find", Look::Main, move |answers| {
        let (name, text) = (answers.text(0).into(), answers.text(1).into());
        let search = Search { name, text, hidden: answers.is_on(2), ..search.clone() };
        Next::Work(Work::new(TITLE, move |watch| find(search, watch)).until_stopped())
    }))
}

fn find(search: Search, watch: &Watch) -> Next {
    let (found, text) = collect(&search, watch);
    show_results(search, found, &text)
}

/// Looks for the items, and says in words how it went.
fn collect(search: &Search, watch: &Watch) -> (Vec<Found>, String) {
    let pattern = Pattern::for_search(&search.name);
    let mut content = Content::new(&search.text);
    let mut found = Vec::new();
    let mut walk = Walk::new(&search.place, watch);
    walk.enter(search.place.path.clone());
    while let Some((folder, items)) = walk.read_next() {
        for item in items {
            if found.len() == MOST || watch.is_stopped() {
                break;
            }
            let (name, kind, hidden) = (item.name(), item.kind(), item.is_hidden());
            if hidden && !search.hidden {
                continue;
            }
            let path = folder.join(&name);
            if (pattern.is_empty() || pattern.fits(&name.to_string_lossy()))
                && content.fits(&search.place, &path, kind, watch)
            {
                let below = path.strip_prefix(&search.place.path).unwrap_or(&path);
                let row = (show_path(&search.place, below), describe(&item, kind));
                found.push(Found { path: path.clone(), hidden, row });
                // A large folder on a server takes a while.
                watch.say(describe_progress(&walk, found.len()));
            }
            if kind == Kind::Folder {
                walk.enter(path);
            }
        }
        if found.len() == MOST {
            break;
        }
        watch.say(describe_progress(&walk, found.len()));
    }
    found.sort_by(|a, b| format::compare_names(&a.row.0, &b.row.0));
    let mut text = describe_progress(&walk, found.len());
    if found.len() == MOST {
        text.push_str(" There can be more. Look for a longer name to see fewer.");
    }
    text.push_str(&walk.describe_gaps());
    if content.unreadable > 0 {
        text.push_str(&format!(" {} could not be read.", count(content.unreadable, "file")));
    }
    (found, text)
}

fn describe_progress(walk: &Walk, found: usize) -> String {
    format!("{} found. {} searched.", format::items(found), count(walk.opened, "folder"))
}

fn show_path(place: &Place, path: &Path) -> String {
    if place.is_local() {
        archive::shown_path(path).to_string_lossy().into_owned()
    } else {
        format::server_path(path)
    }
}

fn describe(item: &Item, kind: Kind) -> String {
    match kind {
        Kind::File => format::size(item.measure().0),
        Kind::Folder => "Folder".into(),
        Kind::Link => "Link".into(),
        Kind::Special => "Special file".into(),
    }
}

fn show_results(search: Search, found: Vec<Found>, text: &str) -> Next {
    let mut form = Form::new(TITLE, text).close("Close");
    let has_found = !found.is_empty();
    if has_found {
        form = form.list(found.iter().map(|found| found.row.clone()).collect());
    }
    let again = search.clone();
    form = form.button("New search", Look::Plain, move |_| ask(&again));
    if has_found {
        form = form.button("Go to", Look::Main, move |answers| {
            found.get(answers.chosen(0)).map_or(Next::Nothing, |found| go_to(&search, found))
        });
    }
    Next::Ask(form)
}

fn go_to(search: &Search, found: &Found) -> Next {
    let item = search.place.with_path(&found.path);
    if !found.hidden || search.shows_hidden {
        return Next::ShowItem(item);
    }
    let title = format!("{} is hidden", format::name(&found.path));
    let text = "The panel does not show hidden files now. The menu Panels can change that.";
    Next::Ask(Form::new(&title, text).button("Open its folder", Look::Main, move |_| {
        item.parent().map_or(Next::Nothing, Next::Open)
    }))
}

/// Looks for a text in files, one block after another.
struct Content {
    /// In small letters. Empty if every item fits.
    text: Vec<u8>,
    buffer: Vec<u8>,
    unreadable: usize,
}

impl Content {
    fn new(text: &str) -> Self {
        let text = text.to_ascii_lowercase().into_bytes();
        let size = if text.is_empty() { 0 } else { BLOCK + text.len() };
        Self { text, buffer: vec![0; size], unreadable: 0 }
    }

    fn fits(&mut self, place: &Place, path: &Path, kind: Kind, watch: &Watch) -> bool {
        if self.text.is_empty() {
            return true;
        }
        // A pipe would block for ever, and a link leads to another file.
        if kind != Kind::File {
            return false;
        }
        let found = match &place.server {
            Some(server) => server
                .open_file(path, 0)
                .map_err(std::io::Error::other)
                .and_then(|mut file| self.search(&mut file, watch)),
            None => File::open(path).and_then(|mut file| self.search(&mut file, watch)),
        };
        found.unwrap_or_else(|_| {
            self.unreadable += 1;
            false
        })
    }

    fn search(&mut self, file: &mut dyn Read, watch: &Watch) -> std::io::Result<bool> {
        let mut kept = 0;
        let mut is_start = true;
        while !watch.is_stopped() {
            let size = file.read(&mut self.buffer[kept..])?;
            let (new, end) = (&mut self.buffer[kept..kept + size], kept + size);
            // Films and pictures are large, and have no text that a person knows.
            if size == 0 || (is_start && new.contains(&0)) {
                return Ok(false);
            }
            is_start = false;
            new.make_ascii_lowercase();
            if contains(&self.buffer[..end], &self.text) {
                return Ok(true);
            }
            // The text can begin in this block and end in the next one.
            kept = end.min(self.text.len() - 1);
            self.buffer.copy_within(end - kept..end, 0);
        }
        Ok(false)
    }
}

fn contains(block: &[u8], text: &[u8]) -> bool {
    let Some((first, rest)) = text.split_first() else { return true };
    let mut at = 0;
    // The standard library skips to a byte much faster than a loop does.
    while let Ok(skipped @ 1..) = (&block[at..]).skip_until(*first) {
        at += skipped;
        if block[at - 1] == *first && block[at..].starts_with(rest) {
            return true;
        }
    }
    false
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::fs;

    use super::*;

    /// The folder `dir`, and a search there.
    fn search(dir: &Path, name: &str, text: &str) -> Search {
        let (place, name, text) = (Place::local(dir), name.into(), text.into());
        Search { place, name, text, hidden: false, shows_hidden: false }
    }

    fn rows(search: &Search) -> Vec<String> {
        let (found, _) = collect(search, &Watch::default());
        found.into_iter().map(|found| found.row.0.replace('\\', "/")).collect()
    }

    fn make(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        dir
    }

    /// Scenario: Find by name
    /// Scenario: Hidden items in a search
    #[test]
    fn names() {
        let dir = make(&[("Report 10.txt", ""), ("a/report 9.txt", "12345"), ("a/b/c.jpg", "")]);
        fs::create_dir_all(dir.path().join(".old/reports")).unwrap();
        let find = |name| rows(&search(dir.path(), name, ""));
        assert_eq!(find("REPORT"), ["a/report 9.txt", "Report 10.txt"]);
        assert_eq!(find("report*"), ["a/report 9.txt", "Report 10.txt"]);
        assert_eq!(find("*.jpg b"), ["a/b", "a/b/c.jpg"]);
        assert_eq!(find("?.jpg"), ["a/b/c.jpg"]);
        assert_eq!(find("eport*"), Vec::<String>::new());
        for all in ["", "*"] {
            assert_eq!(find(all), ["a", "a/b", "a/b/c.jpg", "a/report 9.txt", "Report 10.txt"]);
        }
        let hidden = Search { hidden: true, ..search(dir.path(), "reports", "") };
        assert_eq!(rows(&hidden), [".old/reports"]);
        let (found, text) = collect(&search(dir.path(), "9", ""), &Watch::default());
        assert_eq!(found[0].row.1, "5 B");
        assert_eq!(text, "1 item found. 3 folders searched.");
    }

    /// Scenario: Find by content
    /// Scenario: Files that are not text
    #[test]
    fn contents() {
        let edge = format!("{}Needle here", "n".repeat(BLOCK - 3));
        let dir = make(&[
            ("edge", &edge),
            ("end", "the NEEDLE"),
            ("nee/other", "need le"),
            ("empty", ""),
            ("film", "\0 needle"),
            ("umlaut", "nnÄ"),
        ]);
        let find = |name, text| rows(&search(dir.path(), name, text));
        assert_eq!(find("", "needle"), ["edge", "end"]);
        assert_eq!(find("en", "needle"), ["end"]);
        assert_eq!(find("", "NÄ"), ["umlaut"]);
        assert_eq!(find("", "q"), Vec::<String>::new());
        assert_eq!(find("", "e here"), ["edge"]);
        // Longer than every block that is read.
        assert_eq!(find("", &edge), ["edge"]);
    }

    /// Gives out few bytes at once, like a server.
    struct Slow<'a>(&'a [u8]);

    impl Read for Slow<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let size = self.0.len().min(2);
            self.0.read(&mut buffer[..size])
        }
    }

    #[test]
    fn small_blocks() {
        let watch = Watch::default();
        let search = |text: &str, all: &str| {
            Content::new(text).search(&mut Slow(all.as_bytes()), &watch).unwrap()
        };
        assert!(search("aab", "xaaab") && search("aaab", "aaaaab") && search("b", "aaab"));
        assert!(!search("aab", "abababa") && !search("x", "abc"));
    }

    /// Scenario: Links in a search
    #[cfg(unix)]
    #[test]
    fn links() {
        let dir = make(&[("a/note", "needle")]);
        std::os::unix::fs::symlink("..", dir.path().join("a/up")).unwrap();
        std::os::unix::fs::symlink("note", dir.path().join("a/other")).unwrap();
        let _listener = std::os::unix::net::UnixListener::bind(dir.path().join("a/door")).unwrap();
        assert_eq!(rows(&search(dir.path(), "", "")), ["a", "a/door", "a/note", "a/other", "a/up"]);
        assert_eq!(rows(&search(dir.path(), "", "needle")), ["a/note"]);
    }

    /// Scenario: Folders that cannot be searched
    #[test]
    fn closed_folders() {
        let dir = make(&[("a", "")]);
        let (found, text) = collect(&search(&dir.path().join("a"), "", ""), &Watch::default());
        assert!(found.is_empty());
        assert_eq!(text, "0 items found. 0 folders searched. 1 folder could not be opened.");
    }

    /// Scenario: Too many results
    #[test]
    fn too_many() {
        let dir = tempfile::tempdir().unwrap();
        (0..=MOST).for_each(|number| fs::write(dir.path().join(number.to_string()), "").unwrap());
        let (found, text) = collect(&search(dir.path(), "", ""), &Watch::default());
        assert_eq!(found.len(), MOST);
        assert!(text.contains("There can be more."), "{text}");
    }

    /// Scenario: Stop a search
    #[test]
    fn stopped() {
        let dir = make(&[("a", "")]);
        let watch = Watch::default();
        watch.stop();
        let (found, text) = collect(&search(dir.path(), "", ""), &watch);
        assert!(found.is_empty() && text.contains("Stopped early."), "{text}");
    }
}
