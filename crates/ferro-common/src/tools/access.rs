//! Permissions, owner and group.

#[cfg(unix)]
mod local;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ferro_core::{Kind, Reason};
use ferro_remote::{Connection, Place, Rights};

use super::{Answers, Context, Form, Next, Watch, Work};
use crate::ask::Look;
use crate::format;

const ONLY_ON_SERVERS: &str =
    "Files of Windows have no such permissions. This works for files on servers.";
const TEXT: &str = "Empty fields stay as they are. Ctrl+Z cannot undo this.";

/// The choices and their bits. Only files need the last two, because a folder that can be read
/// can always be opened.
const CHOICES: [(&str, u32); 5] = [
    ("nothing", 0),
    ("read", 4),
    ("read and write", 6),
    ("read and run", 5),
    ("read, write and run", 7),
];
/// Where the bits of the owner, the group and everyone else begin.
const SHIFTS: [u32; 3] = [6, 3, 0];

// The fields of the form. The first three are the choices.
const NUMBER: usize = 3;
const OWNER: usize = 4;
const GROUP: usize = 5;
const INSIDE: usize = 6;

/// More levels would need too many open files.
const DEEPEST: usize = 500;
const LARGEST_LIST: u64 = 1 << 20;

/// One item that is looked at and then changed.
trait Item {
    fn read(&self) -> Result<Rights, Reason>;
    /// The names in a folder.
    fn read_names(&self) -> Result<Vec<OsString>, Reason>;
    /// Opens an item of a folder. A link is not followed.
    fn open(&self, name: &OsStr) -> Result<Box<dyn Item>, Reason>;
    fn set_owner(&self, owner: u32, group: u32) -> Result<(), Reason>;
    fn set_mode(&self, mode: u32) -> Result<(), Reason>;
}

struct ServerItem {
    server: Arc<Connection>,
    path: PathBuf,
}

impl Item for ServerItem {
    fn read(&self) -> Result<Rights, Reason> {
        self.server.read_rights(&self.path)
    }

    fn read_names(&self) -> Result<Vec<OsString>, Reason> {
        let items = self.server.list_folder(&self.path)?;
        Ok(items.into_iter().map(|item| item.name).collect())
    }

    fn open(&self, name: &OsStr) -> Result<Box<dyn Item>, Reason> {
        let path = Place::on(&self.server, self.path.join(name)).path;
        Ok(Box::new(Self { server: Arc::clone(&self.server), path }))
    }

    fn set_owner(&self, owner: u32, group: u32) -> Result<(), Reason> {
        self.server.set_owner(&self.path, owner, group)
    }

    fn set_mode(&self, mode: u32) -> Result<(), Reason> {
        self.server.set_mode(&self.path, mode)
    }
}

fn open(place: &Place, path: &Path) -> Result<Box<dyn Item>, Reason> {
    match &place.server {
        Some(server) => {
            Ok(Box::new(ServerItem { server: Arc::clone(server), path: path.to_path_buf() }))
        }
        #[cfg(unix)]
        None => local::open(path),
        #[cfg(not(unix))]
        None => Err(Reason::System(ONLY_ON_SERVERS.into())),
    }
}

// ----- The form -----

/// The selected items, and their values in words.
struct Found {
    place: Place,
    paths: Vec<PathBuf>,
    has_folder: bool,
    has_file: bool,
    /// The values of the choices, the number, the owner and the group.
    now: [String; 6],
}

pub fn start(context: &Context) -> Next {
    let (place, paths) = (context.here.place.clone(), context.here.selected.clone());
    if cfg!(windows) && place.is_local() {
        return Next::Note(ONLY_ON_SERVERS.into());
    }
    if paths.is_empty() {
        return Next::Note("Select a file or a folder first.".into());
    }
    Next::Work(Work::new("Reading the permissions", |watch| match look(place, paths, watch) {
        Ok(found) => Next::Ask(build_form(&Arc::new(found), &Answers::default(), TEXT)),
        Err(reason) => Next::Note(reason),
    }))
}

fn look(place: Place, paths: Vec<PathBuf>, watch: &Watch) -> Result<Found, String> {
    let (mut items, mut problem) = (Vec::new(), None);
    for path in &paths {
        if watch.is_stopped() {
            break;
        }
        match open(&place, path).and_then(|item| item.read()) {
            Ok(rights) if rights.kind == Kind::Link => {}
            Ok(rights) => items.push(rights),
            Err(reason) => problem = problem.or(Some(format!("{}: {reason}.", format::name(path)))),
        }
    }
    if items.is_empty() {
        let only_links = || "A link has no permissions of its own. Select what it leads to.".into();
        return Err(problem.unwrap_or_else(only_links));
    }
    let has = |folder| items.iter().any(|item| (item.kind == Kind::Folder) == folder);
    let (has_folder, has_file) = (has(true), has(false));
    let now = describe(&place, &items);
    Ok(Found { place, paths, has_folder, has_file, now })
}

/// One value for all items, or nothing if they differ.
fn find_common(items: &[Rights], read: &dyn Fn(&Rights) -> u32) -> Option<u32> {
    let first = read(items.first()?);
    items.iter().all(|item| read(item) == first).then_some(first)
}

fn describe(place: &Place, items: &[Rights]) -> [String; 6] {
    let different = || "different".to_string();
    let [owner, group, others] = SHIFTS.map(|shift| {
        // A folder that can be read and opened counts as read.
        let read = |item: &Rights| match (item.mode >> shift & 7, item.kind) {
            (bits @ (5 | 7), Kind::Folder) => bits & 6,
            (bits @ 1.., Kind::Folder) => bits | 8,
            (bits, _) => bits,
        };
        find_common(items, &read).map_or_else(different, |bits| {
            let choice = CHOICES.iter().find(|(_, other)| *other == bits);
            choice.map_or("something else", |(name, _)| name).to_string()
        })
    });
    let number = find_common(items, &|item| item.mode);
    let number = number.map_or_else(different, |mode| format!("{mode:03o}"));
    let name = |file, number: Option<u32>| {
        number.map_or_else(different, |number| {
            let key = number.to_string();
            look_up(place, file, &key).map_or(key, |(name, _)| name)
        })
    };
    let user = name("passwd", find_common(items, &|item| item.owner));
    let its_group = name("group", find_common(items, &|item| item.group));
    [owner, group, others, number, user, its_group]
}

/// The form with what the person chose before, if it comes back.
fn build_form(found: &Arc<Found>, before: &Answers, text: &str) -> Form {
    let names = format::names(found.paths.iter().map(PathBuf::as_path));
    let mut form = Form::new(&format!("Permissions of {names}"), text);
    let count = if found.has_file { CHOICES.len() } else { 3 };
    for (index, name) in ["Owner may", "Group may", "Everyone else may"].into_iter().enumerate() {
        let same = format!("as it is: {}", found.now[index]);
        let mut values = vec![same.as_str()];
        values.extend(CHOICES[..count].iter().map(|(name, _)| *name));
        form = form.choice(name, &values, before.chosen(index));
    }
    for (index, name) in [(NUMBER, "Or as a number"), (OWNER, "Owner"), (GROUP, "Group")] {
        form = form.text(name, before.text(index), &format!("now {}", found.now[index]));
    }
    if found.has_folder {
        form = form.check("Also everything inside the folders", before.is_on(INSIDE));
    }
    let found = Arc::clone(found);
    form.button("Change", Look::Main, move |answers| {
        let number = answers.text(NUMBER).trim();
        if !number.is_empty() && read_number(number).is_none() {
            return Next::Again("The number needs three or four digits from 0 to 7.".into());
        }
        let is_set = (0..NUMBER).any(|index| answers.chosen(index) > 0)
            || (NUMBER..INSIDE).any(|index| !answers.text(index).trim().is_empty());
        if !is_set {
            return Next::Again("Nothing is set yet.".into());
        }
        let (found, answers) = (Arc::clone(&found), answers.clone());
        let work = Work::new("Changing the permissions", move |watch| {
            match Wish::read(&found.place, &answers) {
                Ok(wish) => Change::new(&found.place, &wish, watch).run(&found.paths),
                Err(reason) => Next::Ask(build_form(&found, &answers, &reason)),
            }
        });
        Next::Work(work.until_stopped())
    })
}

/// The permissions, and whether the number also has the special bits.
fn read_number(text: &str) -> Option<(u32, bool)> {
    let fits = matches!(text.len(), 3 | 4) && text.bytes().all(|c| matches!(c, b'0'..=b'7'));
    let number = u32::from_str_radix(text, 8).ok().filter(|_| fits)?;
    Some((number, text.len() == 4))
}

// ----- Users and groups -----

/// The name and the number of a user or a group, found by one of them.
fn look_up(place: &Place, file: &str, key: &str) -> Option<(String, u32)> {
    let path = format!("/etc/{file}");
    let bytes = match &place.server {
        Some(server) => Connection::read_path(&path)
            .ok()
            .and_then(|path| server.read_beginning(&path, LARGEST_LIST).ok()),
        None => std::fs::read(path).ok(),
    };
    let found = bytes.and_then(|bytes| find_line(&String::from_utf8_lossy(&bytes), key));
    #[cfg(unix)]
    if found.is_none() && place.is_local() {
        return find_line(&local::ask_system(file, key)?, key);
    }
    found
}

/// Both files begin with the name, a password and the number.
fn find_line(text: &str, key: &str) -> Option<(String, u32)> {
    text.lines().find_map(|line| {
        let mut parts = line.split(':');
        let (name, number) = (parts.next()?, parts.nth(1)?);
        // A name from a server must not control the terminal.
        let fits = (name == key || number == key) && !name.contains(char::is_control);
        Some((name.to_string(), number.parse().ok().filter(|_| fits)?))
    })
}

/// The number of a user or a group, or nothing if the field is empty.
fn read_member(place: &Place, file: &str, kind: &str, text: &str) -> Result<Option<u32>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    // The largest number means "no change" for the system.
    let number = text.parse().ok().filter(|number| *number != u32::MAX);
    let number = number.or_else(|| look_up(place, file, text).map(|(_, number)| number));
    number.map(Some).ok_or_else(|| format!("There is no {kind} “{text}”. Nothing was changed."))
}

// ----- Changing -----

/// What the person set. Everything else stays.
#[derive(Default)]
struct Wish {
    choices: [Option<u32>; 3],
    number: Option<(u32, bool)>,
    owner: Option<u32>,
    group: Option<u32>,
    inside: bool,
}

impl Wish {
    fn read(place: &Place, answers: &Answers) -> Result<Self, String> {
        let choice = |index| {
            let at = answers.chosen(index).checked_sub(1)?;
            CHOICES.get(at).map(|(_, bits)| *bits)
        };
        Ok(Self {
            choices: [0, 1, 2].map(choice),
            number: read_number(answers.text(NUMBER).trim()),
            owner: read_member(place, "passwd", "user", answers.text(OWNER))?,
            group: read_member(place, "group", "group", answers.text(GROUP))?,
            inside: answers.is_on(INSIDE),
        })
    }

    /// The new permissions of an item. An item inside a folder keeps whether it is a program.
    fn find_mode(&self, old: u32, is_folder: bool, is_inside: bool) -> u32 {
        let was_program = old & 0o111 != 0;
        let mut new = match self.number {
            // The special bits are meant for the folders. A file inside only loses them.
            Some((number, true)) if is_inside && !is_folder => old & number & 0o7000,
            Some((number, true)) => number & 0o7000,
            _ => old & 0o7000,
        };
        for (shift, choice) in SHIFTS.into_iter().zip(self.choices) {
            let wanted = self.number.map(|(number, _)| number >> shift & 7).or(choice);
            let bits = match wanted {
                None => old >> shift & 7,
                Some(bits) if is_folder => {
                    let opens =
                        bits & 4 != 0 && (is_inside || self.inside || self.number.is_none());
                    bits | u32::from(opens)
                }
                Some(bits) if is_inside => bits & 6 | u32::from(was_program && bits & 4 != 0),
                Some(bits) => bits,
            };
            new |= bits << shift;
        }
        new
    }
}

/// A change that runs, and what it did until now.
struct Change<'a> {
    place: &'a Place,
    wish: &'a Wish,
    watch: &'a Watch,
    done: usize,
    links: usize,
    failed: usize,
    first_problem: String,
}

impl<'a> Change<'a> {
    fn new(place: &'a Place, wish: &'a Wish, watch: &'a Watch) -> Self {
        let first_problem = String::new();
        Self { place, wish, watch, done: 0, links: 0, failed: 0, first_problem }
    }

    fn run(mut self, paths: &[PathBuf]) -> Next {
        for path in paths {
            self.change(open(self.place, path), path, 0);
        }
        Next::Done(self.describe())
    }

    fn is_lost(&self) -> bool {
        self.place.server.as_ref().is_some_and(|server| server.is_lost())
    }

    fn is_over(&self) -> bool {
        self.watch.is_stopped() || self.is_lost()
    }

    fn change(&mut self, item: Result<Box<dyn Item>, Reason>, path: &Path, depth: usize) {
        if self.is_over() {
            return;
        }
        let read = item.and_then(|item| item.read().map(|rights| (item, rights)));
        let (item, rights) = match read {
            Ok(found) => found,
            Err(reason) => return self.fail(path, &reason.to_string()),
        };
        if rights.kind == Kind::Link {
            self.links += 1;
            return;
        }
        let has_content = self.wish.inside && rights.kind == Kind::Folder;
        // Afterwards its owner could not look inside any more.
        let content_first = self.wish.find_mode(rights.mode, true, depth > 0) & 0o500 != 0o500;
        if has_content && content_first {
            self.change_content(&*item, path, depth);
            if self.is_over() {
                return;
            }
        }
        match self.apply(&*item, rights, depth > 0) {
            Ok(()) => self.done += 1,
            Err(reason) => self.fail(path, &reason),
        }
        self.watch.say(format!("{} until now", format::items(self.done)));
        if has_content && !content_first {
            self.change_content(&*item, path, depth);
        }
    }

    fn change_content(&mut self, folder: &dyn Item, path: &Path, depth: usize) {
        if depth == DEEPEST {
            return self.fail(path, "too many folders are inside each other");
        }
        match folder.read_names() {
            Ok(names) => {
                for name in names {
                    self.change(folder.open(&name), &path.join(&name), depth + 1);
                }
            }
            Err(Reason::Permission) => self.fail(path, "you have no permission to look inside"),
            Err(reason) => self.fail(path, &reason.to_string()),
        }
    }

    fn apply(&self, item: &dyn Item, mut rights: Rights, is_inside: bool) -> Result<(), String> {
        let explain = |reason, no_permission: &str| match reason {
            Reason::Permission => no_permission.to_string(),
            reason => reason.to_string(),
        };
        let owner = self.wish.owner.unwrap_or(rights.owner);
        let group = self.wish.group.unwrap_or(rights.group);
        if (owner, group) != (rights.owner, rights.group) {
            let reason = match owner == rights.owner {
                true => {
                    "only root and its owner can change the group, and the owner only to an \
                         own group"
                }
                false => "only root can change the owner",
            };
            item.set_owner(owner, group).map_err(|e| explain(e, reason))?;
            // The system may have taken setuid and setgid away.
            rights = item.read().map_err(|e| e.to_string())?;
        }
        let mode = self.wish.find_mode(rights.mode, rights.kind == Kind::Folder, is_inside);
        if mode != rights.mode {
            let reason = "only root and its owner can change the permissions";
            item.set_mode(mode).map_err(|e| explain(e, reason))?;
        }
        Ok(())
    }

    fn fail(&mut self, path: &Path, reason: &str) {
        self.failed += 1;
        if self.failed == 1 {
            self.first_problem = format!("{}: {reason}", format::name(path));
        }
    }

    fn describe(&self) -> String {
        let mut text = match self.is_lost() {
            true => "The connection was lost. ",
            false if self.watch.is_stopped() => "Stopped. ",
            false => "",
        }
        .to_string();
        text += &format!("Changed {}.", format::items(self.done));
        if self.links > 0 {
            text += &format!(" Links stay as they are: {}.", self.links);
        }
        if self.failed > 0 {
            text += &format!(" {} failed. {}.", self.failed, self.first_problem);
        }
        text
    }
}

#[cfg(all(test, unix))]
mod tests;

/// Scenario: Permissions on Windows
#[cfg(all(test, windows))]
#[test]
fn windows() {
    let files = super::testing::Files::new();
    let next = start(&files.context("from", "to", &["a.txt"]));
    assert!(matches!(next, Next::Note(text) if text == ONLY_ON_SERVERS));
}
