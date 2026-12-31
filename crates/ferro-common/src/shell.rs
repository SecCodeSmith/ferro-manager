//! The command line without its window: what a line means, and running it.

use std::io::Read;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, channel};

use rustix::process::{Pid, Signal, kill_process_group};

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

pub fn parse_line(line: &str) -> Line {
    let line = line.trim();
    if line.is_empty() {
        return Line::Nothing;
    }
    let run = || Line::Run(line.to_string());
    let Some(rest) = line.strip_prefix("cd").filter(|r| r.is_empty() || r.starts_with(' ')) else {
        return run();
    };
    let rest = rest.trim();
    // `cd build && make` needs a real shell. The panel stays where it is then.
    let quoted = rest.contains(['\'', '"', '\\']);
    if !quoted && rest.contains(['&', '|', ';', '$', '`', '<', '>', '*']) {
        return run();
    }
    match rest {
        "" => return Line::Home,
        "-" => return Line::Back,
        _ => {}
    }
    match shlex::split(rest) {
        Some(words) if quoted && words.len() == 1 => Line::Go(words[0].clone()),
        _ if quoted => run(),
        // A name with spaces works without quotes too.
        _ => Line::Go(rest.to_string()),
    }
}

/// The folder that `cd` means.
pub fn resolve_folder(text: &str, here: &Path, home: &Path) -> PathBuf {
    let path = match text.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            home.join(rest.trim_start_matches('/'))
        }
        _ => here.join(text),
    };
    let mut clean = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                clean.pop();
            }
            std::path::Component::CurDir => {}
            other => clean.push(other),
        }
    }
    clean
}

/// A file name as one word for the shell, which it can never read as an option.
pub fn quote_word(name: &str) -> String {
    let name = if name.starts_with('-') { format!("./{name}") } else { name.to_string() };
    let plain = |c: char| c.is_alphanumeric() || "._-+/".contains(c);
    if !name.is_empty() && name.chars().all(plain) {
        return name;
    }
    format!("'{}'", name.replace('\'', "'\\''"))
}

pub enum News {
    Output(Vec<u8>),
    End(ExitStatus),
}

/// A command with everything that it started.
pub struct Running {
    pub news: Receiver<News>,
    group: Option<Pid>,
}

impl Running {
    /// Starts a line in the person's shell. It cannot ask anything, because it has no input.
    pub fn start(line: &str, folder: &Path) -> std::io::Result<Self> {
        let shell = std::env::var_os("SHELL").filter(|shell| Path::new(shell).is_absolute());
        let (mut output, end) = std::io::pipe()?;
        let mut child = Command::new(shell.unwrap_or_else(|| "/bin/sh".into()))
            .arg("-c")
            .arg(line)
            .current_dir(folder)
            .env("PWD", folder)
            .env("TERM", "dumb")
            .stdin(Stdio::null())
            .stdout(end.try_clone()?)
            .stderr(end)
            .process_group(0)
            .spawn()?;
        let group = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
        let (send, news) = channel();
        let text = send.clone();
        // This thread ends when the last program that writes to the output ends.
        let reader = std::thread::spawn(move || {
            let mut buffer = [0; 16 * 1024];
            while let Ok(count @ 1..) = output.read(&mut buffer) {
                if text.send(News::Output(buffer[..count].to_vec())).is_err() {
                    break;
                }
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

    /// Asks the command and its children to end, or forces them. The signal of a terminal's Ctrl+C
    /// would not do, because programs can inherit that it is ignored.
    pub fn stop(&self, force: bool) {
        if let Some(group) = self.group {
            let signal = if force { Signal::KILL } else { Signal::TERM };
            // It may have ended in this moment.
            let _ = kill_process_group(group, signal);
        }
    }
}

/// How a command ended, if it did not end well.
pub fn problem(status: ExitStatus) -> Option<String> {
    match (status.code(), status.signal()) {
        (Some(0), _) => None,
        (Some(code), _) => Some(format!("ended with error {code}")),
        (_, Some(_)) => Some("was stopped".into()),
        _ => Some("ended with an error".into()),
    }
}

#[cfg(test)]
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
