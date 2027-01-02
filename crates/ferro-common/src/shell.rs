//! The command line without its window: what a line means, and running it.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::io::Read;
use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, channel};

#[cfg(unix)]
use unix as system;
#[cfg(windows)]
use windows as system;

pub(crate) use system::{Group, prepare_group};
pub use system::{
    QUOTES, build_command, choose_folder, parse_line, problem, quote_path, quote_word, read_word,
    resolve_folder,
};

/// What a line asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Line {
    Nothing,
    /// `cd` alone.
    Home,
    /// `cd -`.
    Back,
    /// `cd` with a folder, as it was written but without quotes.
    Go(String),
    /// Everything else is for the shell.
    Run(String),
}

/// The word at the end of an unfinished line.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Word {
    /// Where it begins in the line.
    pub start: usize,
    /// What it means, without quotes.
    pub text: String,
    /// It begins with a `~` without quotes, so this is the home folder and no name.
    pub is_home: bool,
    /// The quote that is still open.
    pub quote: Option<char>,
    /// The first word of this command, unless it is this one.
    pub command: Option<String>,
}

impl Word {
    pub fn is_for_cd(&self) -> bool {
        self.command.as_deref() == Some("cd")
    }

    /// The folder after `cd`. Without quotes and other signs it can have spaces, see [`Line::Go`].
    fn after_cd(line: &str, cd: &str, signs: &[char]) -> Option<Self> {
        let text = line.trim_start().strip_prefix(cd)?.trim_start();
        (!text.contains(signs)).then(|| Self {
            start: line.len() - text.len(),
            text: text.into(),
            is_home: text.starts_with('~'),
            quote: None,
            command: Some("cd".into()),
        })
    }

    /// Goes through the line like the shell does. `escapes` knows, from the open quote, a sign and
    /// the next one, whether the sign takes the meaning of the next one away.
    fn at_end(line: &str, escapes: fn(Option<char>, char, char) -> bool) -> Self {
        let mut word = Self::default();
        let mut signs = line.char_indices().peekable();
        while let Some((at, c)) = signs.next() {
            let next = signs.peek().map_or(c, |(_, next)| *next);
            match word.quote {
                quote if escapes(quote, c, next) => word.text.extend(signs.next().map(|_| next)),
                Some(quote) if c == quote => word.quote = None,
                None if QUOTES.contains(&c) => word.quote = Some(c),
                None if "|&;(".contains(c) => word = Self { start: at + 1, ..Self::default() },
                // After `<` and `>` there is a file, and never a program.
                None if c.is_whitespace() || "<>".contains(c) => {
                    let text = std::mem::take(&mut word.text);
                    if at > word.start || !c.is_whitespace() {
                        word.command.get_or_insert(text);
                    }
                    word.start = at + c.len_utf8();
                    word.is_home = false;
                }
                None if c == '~' && at == word.start => {
                    word.is_home = true;
                    word.text.push(c);
                }
                _ => word.text.push(c),
            }
        }
        word
    }
}

pub enum News {
    /// Text in UTF-8, if the command writes text. A letter can be cut in half.
    Output(Vec<u8>),
    End(ExitStatus),
}

/// A command with everything that it started.
pub struct Running {
    pub news: Receiver<News>,
    group: Group,
}

impl Running {
    /// Starts a line in the person's shell. It cannot ask anything, because it has no input.
    pub fn start(line: &str, folder: &Path) -> std::io::Result<Self> {
        let (mut output, end) = std::io::pipe()?;
        let mut command = build_command(line, folder)?;
        prepare_group(&mut command);
        command.env("TERM", "dumb").stdin(Stdio::null()).stdout(end.try_clone()?).stderr(end);
        let mut child = command.spawn()?;
        // It holds the output open.
        drop(command);
        let group = Group::new(&child);
        let (send, news) = channel();
        let text = send.clone();
        // This thread ends when the last program that writes to the output ends.
        let reader = std::thread::spawn(move || {
            let (mut buffer, mut decoder) = ([0; 16 * 1024], system::Decoder::new());
            while let Ok(count @ 1..) = output.read(&mut buffer) {
                let ready = decoder.decode(&buffer[..count]);
                if !ready.is_empty() && text.send(News::Output(ready)).is_err() {
                    return;
                }
            }
            let rest = decoder.finish();
            if !rest.is_empty() {
                let _ = text.send(News::Output(rest));
            }
        });
        std::thread::spawn(move || {
            let status = child.wait();
            // A program in the background, like `firefox &`, may keep the output open.
            for _ in 0..20 {
                if reader.is_finished() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            if let Ok(status) = status {
                let _ = send.send(News::End(status));
            }
        });
        Ok(Self { news, group })
    }

    /// Asks the command and its children to end, or forces them.
    pub fn stop(&self, force: bool) {
        self.group.stop(force);
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn finish(running: &Running) -> (String, ExitStatus) {
        let mut text = Vec::new();
        loop {
            match running.news.recv_timeout(Duration::from_secs(10)).unwrap() {
                News::Output(more) => text.extend(more),
                News::End(status) => return (String::from_utf8(text).unwrap(), status),
            }
        }
    }

    /// Scenario: Change the folder
    #[test]
    fn change_folder() {
        assert_eq!(parse_line("  "), Line::Nothing);
        assert_eq!(parse_line("cd"), Line::Home);
        assert_eq!(parse_line("cd -"), Line::Back);
        assert_eq!(parse_line(" cd  /srv "), Line::Go("/srv".into()));
        assert_eq!(parse_line("cd My files"), Line::Go("My files".into()));
        assert_eq!(parse_line("cd 'a & b'"), Line::Go("a & b".into()));
        assert_eq!(parse_line(r"cd My\ files"), Line::Go("My files".into()));
        for line in ["cd build && make", "cdrecord x", "cd $X", "cd 'a", "ls"] {
            assert_eq!(parse_line(line), Line::Run(line.into()));
        }
        let to = |text| resolve_folder(text, Path::new("/srv/web"), Path::new("/home/anna"));
        assert_eq!(to(".."), Path::new("/srv"));
        assert_eq!(to("../../.."), Path::new("/"));
        assert_eq!(to("~/a/./b"), Path::new("/home/anna/a/b"));
        assert_eq!(to("~"), Path::new("/home/anna"));
        assert_eq!(to("~x"), Path::new("/srv/web/~x"));
        assert_eq!(to("/etc"), Path::new("/etc"));
    }

    /// Scenario: Names as words
    #[test]
    fn words() {
        assert_eq!(quote_word("a.txt"), "a.txt");
        assert_eq!(quote_word("My file"), "'My file'");
        assert_eq!(quote_word("-rf"), "./-rf");
        assert_eq!(quote_word("it's; rm x"), r"'it'\''s; rm x'");
        for name in ["a b", "it's", "$HOME", "-x", "ä ö", "a\nb"] {
            let line = format!("printf %s {}", quote_word(name));
            let (text, _) = finish(&Running::start(&line, Path::new("/")).unwrap());
            assert_eq!(text.trim_start_matches("./"), name);
        }
    }

    /// Scenario: Run a command
    #[test]
    fn run() {
        let running = Running::start("pwd; echo wrong >&2; exit 3", Path::new("/usr")).unwrap();
        let (text, status) = finish(&running);
        assert_eq!(text, "/usr\nwrong\n");
        assert_eq!(problem(status).unwrap(), "ended with error 3");
        let (_, status) = finish(&Running::start("true", Path::new("/")).unwrap());
        assert_eq!(problem(status), None);
        assert!(Running::start("true", Path::new("/does/not/exist")).is_err());
    }

    /// Scenario: A command that wants input
    #[test]
    fn no_input() {
        let (text, _) = finish(&Running::start("cat; echo done", Path::new("/")).unwrap());
        assert_eq!(text, "done\n");
    }

    /// Scenario: Stop a command
    #[test]
    fn stop() {
        let start = Instant::now();
        let running = Running::start("sleep 60 | cat; echo no", Path::new("/")).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        running.stop(false);
        let (text, status) = finish(&running);
        assert!(start.elapsed() < Duration::from_secs(5));
        assert_eq!((text.as_str(), problem(status).as_deref()), ("", Some("was stopped")));
        // This one refuses to end, so it has to be forced.
        let running = Running::start("trap '' TERM; echo on; sleep 60", Path::new("/")).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        running.stop(false);
        running.stop(true);
        assert!(problem(finish(&running).1).is_some());
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    /// Scenario: A program in the background
    #[test]
    fn background() {
        let start = Instant::now();
        let running = Running::start("sleep 60 & echo $!", Path::new("/")).unwrap();
        let (_, status) = finish(&running);
        assert!(status.success() && start.elapsed() < Duration::from_secs(5));
        running.stop(true);
    }
}
