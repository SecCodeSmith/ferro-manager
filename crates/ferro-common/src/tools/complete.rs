//! Completing names in the command line.

use std::ffi::OsString;
use std::path::{MAIN_SEPARATOR, Path, PathBuf, is_separator};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use super::{View, archive};
use crate::ask::ONLY_CD_ON_SERVER;
use crate::shell::{self, Word};
use crate::sys::read_program_name;

/// A folder in a network that is away must not hold up the app.
const LONGEST_WAIT: Duration = Duration::from_millis(300);
const NO_NAME: &str = "No name here begins like this.";
const TOO_SLOW: &str = "This folder takes too long to read.";
const NOT_SHOWN: &str = "On a server Tab knows only the folders that the panel shows.";

/// The line after Tab.
#[derive(Debug, PartialEq, Eq)]
pub struct Completed {
    pub line: String,
    /// Bytes before the cursor.
    pub at: usize,
    /// What there is to say, or nothing.
    pub note: String,
}

/// A name that fits.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Hit {
    name: String,
    folder: bool,
}

/// What a word can stand for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wanted {
    Anything,
    Folders,
    Programs,
    ProgramsAndFolders,
}

/// Completes the word before the cursor, seen from a panel. The note gets this many columns.
pub fn complete(line: &str, at: usize, view: &View, columns: usize) -> Completed {
    let (before, after) = line.split_at(at);
    let word = shell::read_word(before);
    let say = |note: String| Completed { line: line.into(), at, note };
    let is_local = view.place.is_local();
    let separates = |c: char| if is_local { is_separator(c) } else { c == '/' };
    // Only the person can mean the home folder. A folder can have the name `~` too.
    let is_home = word.is_home && word.text.chars().nth(1).is_none_or(separates);
    let as_written = |path: String, separator: char| match path.starts_with('~') && !is_home {
        true => format!(".{separator}{path}"),
        false => path,
    };
    let cut = word.text.rfind(separates).map_or(0, |index| index + 1);
    let (folder, start) = word.text.split_at(cut);

    let searched = as_written(folder.to_string(), '/');
    let mut hits = match find_hits(&word, is_home, &searched, start, view) {
        Ok(hits) => hits,
        Err(reason) => return say(reason.into()),
    };
    hits.sort_unstable();
    hits.dedup();
    let separator = match folder.chars().next_back() {
        Some(written) => written,
        None if is_local => MAIN_SEPARATOR,
        None => '/',
    };
    let (name, note) = match hits.as_slice() {
        [] => return say(NO_NAME.into()),
        [only] if only.folder => (format!("{}{separator}", only.name), String::new()),
        [only] => (only.name.clone(), String::new()),
        [first, others @ ..] => {
            let common = find_common_start(&first.name, others);
            let note = list_names(&hits, separator, columns);
            if common.len() <= start.len() {
                return say(note);
            }
            (common.to_string(), note)
        }
    };
    let is_finished = matches!(hits.as_slice(), [only] if !only.folder);
    let quoted =
        shell::quote_path(&as_written(format!("{folder}{name}"), separator), word.is_for_cd());
    // The quote after the cursor belongs to the old word.
    let after = word.quote.and_then(|quote| after.strip_prefix(quote)).unwrap_or(after);
    let mut line = format!("{}{quoted}", &before[..word.start]);
    if is_finished && !after.starts_with(' ') {
        line.push(' ');
    }
    // An unfinished word goes on before its last quote.
    let goes_on = !is_finished && quoted.ends_with(shell::QUOTES);
    let at = line.len() - usize::from(goes_on);
    line.push_str(after);
    Completed { line, at, note }
}

fn find_hits(
    word: &Word,
    is_home: bool,
    folder: &str,
    start: &str,
    view: &View,
) -> Result<Vec<Hit>, &'static str> {
    // These are whole names already, and only the separator is missing.
    if start == ".." || (is_home && word.text == "~") {
        return Ok(vec![Hit { name: start.into(), folder: true }]);
    }
    let here = &view.place.path;
    let home = match &view.place.server {
        Some(server) => server.home().to_path_buf(),
        None => crate::home(),
    };
    let wanted = match word.command {
        _ if word.is_for_cd() => Wanted::Folders,
        Some(_) => Wanted::Anything,
        None if folder.is_empty() => Wanted::Programs,
        None => Wanted::ProgramsAndFolders,
    };
    // Ferro itself knows `cd`, so it is in no folder.
    let own = (wanted == Wanted::Programs && fits("cd", start))
        .then(|| Hit { name: "cd".into(), folder: false });
    let resolve = || archive::resolve_folder(folder, &view.place, &home);
    if !view.place.is_local() {
        return match wanted {
            Wanted::Folders if resolve() != *here => Err(NOT_SHOWN),
            Wanted::Folders => {
                let folders = view.entries.iter().filter(|entry| entry.folder);
                let names = folders.filter_map(|entry| choose_name(entry.name.clone(), start));
                Ok(names.map(|name| Hit { name, folder: true }).collect())
            }
            Wanted::Programs => Ok(own.into_iter().collect()),
            _ => Err(ONLY_CD_ON_SERVER),
        };
    }
    let folders: Vec<PathBuf> = match wanted {
        Wanted::Programs => {
            let path = std::env::var_os("PATH").unwrap_or_default();
            std::env::split_paths(&path).filter(|folder| folder.is_absolute()).collect()
        }
        _ => vec![resolve()],
    };
    let (start, found) = (start.to_string(), Arc::new(Mutex::new(Vec::new())));
    let all = Arc::clone(&found);
    let is_all = wait_shortly(Box::new(move |is_late| {
        for folder in folders.iter().take_while(|_| !is_late.load(Ordering::Relaxed)) {
            let more = read_names(folder, &start, wanted);
            all.lock().unwrap_or_else(PoisonError::into_inner).extend(more);
        }
    }));
    let mut hits = std::mem::take(&mut *found.lock().unwrap_or_else(PoisonError::into_inner));
    hits.extend(own);
    if hits.is_empty() && !is_all { Err(TOO_SLOW) } else { Ok(hits) }
}

/// Runs work that can hang on another thread. Returns whether it ended in time. Later it can see
/// that nobody waits any more.
pub(super) fn wait_shortly(work: Box<dyn FnOnce(&AtomicBool) + Send>) -> bool {
    let (send, end) = channel::<()>();
    let is_late = Arc::new(AtomicBool::new(false));
    let late = Arc::clone(&is_late);
    std::thread::spawn(move || {
        work(&late);
        drop(send);
    });
    let ended = end.recv_timeout(LONGEST_WAIT) == Err(RecvTimeoutError::Disconnected);
    is_late.store(!ended, Ordering::Relaxed);
    ended
}

/// The names in a folder that fit. A folder that cannot be read has none.
fn read_names(folder: &Path, start: &str, wanted: Wanted) -> Vec<Hit> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let hits = entries.filter_map(|entry| {
        let name = choose_name(entry.file_name(), start)?;
        let kind = entry.file_type().ok()?;
        let folder = kind.is_dir() || (kind.is_symlink() && entry.path().is_dir());
        let name = match wanted {
            Wanted::Anything => name,
            Wanted::Folders | Wanted::ProgramsAndFolders if folder => name,
            Wanted::Programs | Wanted::ProgramsAndFolders if !folder => {
                read_program_name(&entry.path())?
            }
            _ => return None,
        };
        Some(Hit { name, folder })
    });
    hits.collect()
}

/// The name as a text if it fits and can be typed. Hidden names need their dot.
fn choose_name(name: OsString, start: &str) -> Option<String> {
    let name = name.into_string().ok()?;
    let is_hidden = start.is_empty() && name.starts_with('.');
    // Only a server can have a name with this quote on Windows.
    let odd = |c: char| c.is_control() || (cfg!(windows) && c == '"');
    (!is_hidden && fits(&name, start) && !name.contains(odd)).then_some(name)
}

/// On Windows the case of a letter does not matter.
fn is_same(a: char, b: char) -> bool {
    a == b || (cfg!(windows) && a.to_lowercase().eq(b.to_lowercase()))
}

fn fits(name: &str, start: &str) -> bool {
    let mut letters = name.chars();
    start.chars().all(|a| letters.next().is_some_and(|b| is_same(a, b)))
}

fn find_common_start<'a>(first: &'a str, others: &[Hit]) -> &'a str {
    others.iter().fold(first, |common, other| {
        let same = common.chars().zip(other.name.chars()).take_while(|(a, b)| is_same(*a, *b));
        &common[..same.map(|(a, _)| a.len_utf8()).sum()]
    })
}

/// `12 names fit: a.txt, b.txt, …`, with as many names as there is room for.
fn list_names(hits: &[Hit], separator: char, columns: usize) -> String {
    let mut text = format!("{} names fit: ", hits.len());
    // The comma that the first name does not need makes room for the end.
    let mut room = columns.saturating_sub(text.len() + 1);
    for (index, hit) in hits.iter().enumerate() {
        let length = hit.name.chars().count() + usize::from(hit.folder) + 2;
        if length > room && index > 0 {
            text.push_str(", …");
            break;
        }
        room = room.saturating_sub(length);
        text.push_str(if index > 0 { ", " } else { "" });
        text.push_str(&hit.name);
        if hit.folder {
            text.push(separator);
        }
    }
    text
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use ferro_remote::Place;

    use super::*;

    struct Test {
        _dir: tempfile::TempDir,
        view: View,
    }

    impl Test {
        /// A panel with these names. The ones with `/` at the end are folders.
        fn new(names: &[&str]) -> Self {
            let dir = tempfile::tempdir().unwrap();
            for name in names {
                match name.strip_suffix('/') {
                    Some(folder) => std::fs::create_dir_all(dir.path().join(folder)).unwrap(),
                    None => std::fs::write(dir.path().join(name), "").unwrap(),
                }
            }
            let (entries, selected) = (Vec::new(), Vec::new());
            let place = Place::local(dir.path());
            Self {
                _dir: dir,
                view: View { place, entries, selected, marked: false, filter: String::new() },
            }
        }

        /// The line after Tab and the note. A `|` is the cursor, and `/` the separator.
        fn tab(&self, line: &str) -> (String, String) {
            let at = line.find('|').unwrap();
            let native = |text: String| text.replace('/', std::path::MAIN_SEPARATOR_STR);
            let line = native(line.replacen('|', "", 1));
            let mut done = complete(&line, at, &self.view, 40);
            done.line.insert(done.at, '|');
            let plain = |text: String| text.replace(std::path::MAIN_SEPARATOR, "/");
            (plain(done.line), plain(done.note))
        }

        fn line(&self, line: &str) -> String {
            self.tab(line).0
        }
    }

    /// Scenario: One name fits
    #[test]
    fn one() {
        let test = Test::new(&["notes.txt", "photos/", "photos/a.jpg"]);
        assert_eq!(test.tab("cat no|"), ("cat notes.txt |".into(), String::new()));
        assert_eq!(test.line("cat ph|"), "cat photos/|");
        assert_eq!(test.line("cat photos/|"), "cat photos/a.jpg |");
        assert_eq!(test.line("cat no| x"), "cat notes.txt| x");
        assert_eq!(test.line("cat photos/..|"), "cat photos/../|");
        assert_eq!(test.line("echo x >no|"), "echo x >notes.txt |");
    }

    /// Scenario: A folder with the name of the home folder
    #[test]
    fn named_like_home() {
        let test = Test::new(&["~/", "~/inside"]);
        let quoted = if cfg!(windows) { "rm .\\~\\" } else { "rm './~/'" };
        let quoted = quoted.replace('\\', "/");
        let typed: &[&str] = match cfg!(windows) {
            true => &["rm |", "rm \"~|", "rm ./~|"],
            false => &["rm |", "rm '~|", "rm '~'|", "rm \\~|", "rm ./~|"],
        };
        for line in typed {
            assert_eq!(test.line(line).replace('|', ""), quoted, "{line}");
        }
        let line = if cfg!(windows) { "ls \"~/in|" } else { "ls '~/in|" };
        assert!(test.line(line).contains("./~/inside"), "{}", test.line(line));
    }

    /// Scenario: Several names fit
    #[test]
    fn several() {
        let test = Test::new(&["photo1.jpg", "photo2.jpg", "photos/", ".hidden"]);
        let (line, note) = test.tab("ls p|");
        assert_eq!(
            (line.as_str(), note.as_str()),
            ("ls photo|", "3 names fit: photo1.jpg, photo2.jpg, …")
        );
        assert_eq!(test.line("ls photo|"), "ls photo|");
        // Hidden names need their dot.
        assert!(test.tab("ls |").1.starts_with("3 "));
        assert_eq!(test.line("ls .h|"), "ls .hidden |");
    }

    /// Scenario: No name fits
    #[test]
    fn none() {
        let test = Test::new(&["a"]);
        for line in ["cat x|", "cat nowhere/|", "cat $HOME/|"] {
            assert_eq!(test.tab(line), (line.into(), NO_NAME.into()));
        }
    }

    /// Scenario: Complete a folder for cd
    #[test]
    fn folders() {
        let test = Test::new(&["work.txt", "work/", "My files/", "My files/a b/"]);
        assert_eq!(test.line("cd wo|"), "cd work/|");
        let quote = shell::QUOTES[0];
        let quoted = |text: &str| text.replace('"', &quote.to_string());
        assert_eq!(test.line("cd My fi|"), quoted("cd \"My files/|\""));
        assert_eq!(test.line(&quoted("cd \"My files/|\"")), quoted("cd \"My files/a b/|\""));
    }

    /// Scenario: Names that cannot be typed
    #[test]
    fn untypable() {
        for name in ["a\nb", "a\u{1b}[2J"] {
            assert_eq!(choose_name(name.into(), "a"), None);
        }
        assert_eq!(choose_name("ab".into(), "a").as_deref(), Some("ab"));
    }

    /// Scenario: A slow folder
    #[test]
    fn slow() {
        let (start, seen) = (std::time::Instant::now(), Arc::new(AtomicBool::new(false)));
        let late = Arc::clone(&seen);
        let is_all = wait_shortly(Box::new(move |is_late| {
            while !is_late.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(5));
            }
            late.store(true, Ordering::Relaxed);
        }));
        assert!(!is_all && start.elapsed() < Duration::from_secs(3));
        // The work ends too, and does not go on for nobody.
        std::thread::sleep(Duration::from_millis(200));
        assert!(seen.load(Ordering::Relaxed));
        assert!(wait_shortly(Box::new(|_| {})));
    }

    #[cfg(windows)]
    #[test]
    fn windows_words() {
        let test = Test::new(&["Notes 1.txt", "run.bat", "sub dir/"]);
        assert_eq!(test.line("type no|"), "type \"Notes 1.txt\" |");
        assert_eq!(test.line("./r|"), "./run |");
        let done = complete("cd /d su", 8, &test.view, 40);
        assert_eq!((done.line.as_str(), done.at), ("cd /d \"sub dir\\\"", 15));
        assert_eq!(test.line("notepa|"), "notepad |");
    }

    /// Scenario: Complete a program
    #[cfg(unix)]
    #[test]
    fn programs() {
        use std::os::unix::fs::PermissionsExt;
        let test = Test::new(&["run.sh", "read.txt", "rooms/"]);
        let path = test.view.place.path.join("run.sh");
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        for (before, after) in [
            ("mkfif|", "mkfifo |"),
            ("ls | mkfif|", "ls | mkfifo |"),
            ("ls && mkfif|", "ls && mkfifo |"),
            ("./ru|", "./run.sh |"),
            ("./ro|", "./rooms/|"),
            ("./re|", "./re|"),
        ] {
            // The first `|` is the cursor of a test.
            let at = before.rfind('|').unwrap();
            let done = complete(&before[..at], at, &test.view, 40);
            assert_eq!(format!("{}|", done.line), after);
        }
    }

    /// Scenario: Complete in the home folder
    #[cfg(unix)]
    #[test]
    fn home() {
        let test = Test::new(&[]);
        assert_eq!(test.line("ls ~|"), "ls ~/|");
        assert_eq!(shell::quote_path("~/My files/", false), "~/'My files/'");
        assert_eq!(shell::read_word("ls ~/'My files/'").text, "~/My files/");
        assert_eq!(shell::quote_path("~x", false), "'~x'");
    }

    /// Scenario: Names with spaces and quotes
    #[cfg(unix)]
    #[test]
    fn quotes() {
        let test = Test::new(&["it's here", "My files/", "My files/a $b", "-rf", "c d 1", "c d 2"]);
        for (before, after) in [
            ("cat it|", r"cat 'it'\''s here' |"),
            (r"cat it\'s\ h|", r"cat 'it'\''s here' |"),
            ("cat \"it's h|\"", r"cat 'it'\''s here' |"),
            ("cat 'My|", "cat 'My files/|'"),
            ("cat 'My files/|'", "cat 'My files/a $b' |"),
            ("cat 'My files/'|", "cat 'My files/a $b' |"),
            ("cat -r|", "cat ./-rf |"),
            ("cat c|", "cat 'c d |'"),
            ("cat 'c d 1|'", "cat 'c d 1' |"),
        ] {
            assert_eq!(test.line(before), after, "{before}");
        }
        // The shell reads back exactly what Ferro means.
        for name in ["a b", "it's", "\"", "\\", "$x`y`", "ä&;|<>()"] {
            let line = format!("x {}", shell::quote_path(name, false));
            assert_eq!(shell::read_word(&line).text, name);
            assert_eq!(shlex::split(&line).unwrap()[1], name);
        }
    }
}
