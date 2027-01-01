//! Lines for the shell of the person, and groups of programs.

use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};

use rustix::process::{Pid, Signal, kill_process_group};

use super::{Line, Word};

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

/// What a word can be written in.
pub const QUOTES: [char; 2] = ['\'', '"'];

/// The word at the end of an unfinished line.
pub fn read_word(line: &str) -> Word {
    let signs = ['\'', '"', '\\', '&', '|', ';', '(', '$', '`', '<', '>'];
    Word::after_cd(line, "cd ", &signs).unwrap_or_else(|| {
        Word::at_end(line, |quote, c, next| match quote {
            None => c == '\\',
            Some('"') => c == '\\' && "\"\\$`".contains(next),
            Some(_) => false,
        })
    })
}

/// A path as one word for the shell. It knows the `~` of the home folder only without quotes.
pub fn quote_path(path: &str, _for_cd: bool) -> String {
    match path.strip_prefix("~/") {
        Some("") => path.into(),
        Some(rest) => format!("~/{}", quote_word(rest)),
        None => quote_word(path),
    }
}

/// A command that runs a line in the person's shell.
pub fn build_command(line: &str, folder: &Path) -> std::io::Result<Command> {
    let shell = std::env::var_os("SHELL").filter(|shell| Path::new(shell).is_absolute());
    let mut command = Command::new(shell.unwrap_or_else(|| "/bin/sh".into()));
    command.arg("-c").arg(line).current_dir(folder).env("PWD", folder);
    Ok(command)
}

/// The folder for a program that gets a file with its whole path.
pub fn choose_folder(folder: &Path) -> PathBuf {
    folder.to_path_buf()
}

/// Separates a command from Ferro, so that it can be stopped with everything that it started.
pub(super) fn prepare_group(command: &mut Command) {
    command.process_group(0);
}

/// A command with everything that it started.
pub(super) struct Group(Option<Pid>);

impl Group {
    pub fn new(child: &Child) -> Self {
        Self(i32::try_from(child.id()).ok().and_then(Pid::from_raw))
    }

    /// The signal of a terminal's Ctrl+C would not do, because programs can inherit that it is
    /// ignored.
    pub fn stop(&self, force: bool) {
        if let Some(group) = self.0 {
            let signal = if force { Signal::KILL } else { Signal::TERM };
            // It may have ended in this moment.
            let _ = kill_process_group(group, signal);
        }
    }
}

/// Makes UTF-8 of the output. Here it is that already.
pub(super) struct Decoder;

impl Decoder {
    pub fn new() -> Self {
        Self
    }

    pub fn decode(&mut self, bytes: &[u8]) -> Vec<u8> {
        bytes.to_vec()
    }

    pub fn finish(&mut self) -> Vec<u8> {
        Vec::new()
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
