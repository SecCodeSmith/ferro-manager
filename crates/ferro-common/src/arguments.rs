//! What a person writes after the name of the program.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::about::{self, Page};

/// What the program has to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    /// Print this text and end.
    Print(String),
    /// Write the extension for VS Code to the output and end.
    WriteExtension,
    Open(Opening),
}

/// What the panels show first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Opening {
    /// At most two, left and right.
    pub folders: Vec<PathBuf>,
    /// The name of a saved connection, or an address.
    pub server: Option<String>,
    /// VS Code can use every server at once.
    pub shares: bool,
}

/// Reads the arguments without the name of the program. An error is a text for the person.
pub fn read(
    program: &str,
    arguments: impl IntoIterator<Item = OsString>,
) -> Result<Request, String> {
    let mut opening = Opening::default();
    let mut arguments = arguments.into_iter();
    let mut only_folders = false;
    while let Some(argument) = arguments.next() {
        if only_folders || !argument.as_encoded_bytes().starts_with(b"-") {
            opening.folders.push(find_folder(argument.as_ref()));
            continue;
        }
        let text = argument.to_string_lossy();
        let (option, value) = match text.split_once('=') {
            Some((option, value)) if option.starts_with("--") => (option, Some(value.to_string())),
            _ => (&*text, None),
        };
        let printed = match option {
            "-c" | "--connect" => {
                let next = || arguments.next().map(|next| next.to_string_lossy().into_owned());
                let server = value.or_else(next).filter(|server| !server.trim().is_empty());
                opening.server = Some(server.ok_or_else(|| {
                    explain(program, &format!("{option} needs a saved connection or an address."))
                })?);
                continue;
            }
            _ if value.is_some() => None,
            "--vscode-extension" => return Ok(Request::WriteExtension),
            "--" => {
                only_folders = true;
                continue;
            }
            "--share" => {
                opening.shares = true;
                continue;
            }
            "-h" | "--help" => Some(help(program)),
            "-V" | "--version" => Some(describe_version()),
            "--notes" => Some(Page::Notes.text()),
            "--licence" | "--license" => Some(Page::Licence.text()),
            _ => None,
        };
        return match printed {
            Some(text) => Ok(Request::Print(text)),
            None => Err(explain(program, &format!("There is no option {text}."))),
        };
    }
    match opening.folders.len() {
        0..=2 => Ok(Request::Open(opening)),
        _ => Err(explain(program, "Ferro has two panels, so it takes at most two folders.")),
    }
}

fn explain(program: &str, problem: &str) -> String {
    format!("{problem}\n{program} --help shows what is possible.")
}

fn describe_version() -> String {
    format!("{}, a two-panel file manager\n{}", about::title(), about::summary())
}

fn help(program: &str) -> String {
    format!(
        "{version}

Usage: {program} [OPTIONS] [LEFT FOLDER] [RIGHT FOLDER]

Without a folder, a panel shows the home folder, or the last one if the settings say so.

Options:
  -c, --connect SERVER   Open a server in the left panel. SERVER is the name of a saved
                         connection, or an address such as anna@example.org:22/folder
      --share            Let VS Code use every server that you open
      --vscode-extension Print the extension for VS Code as a .vsix file
      --notes            Print the release notes
      --licence          Print the licence
  -h, --help             Print this help
  -V, --version          Print the version
      --                 Everything after this is a folder, even if it starts with -

Examples:
  {program} . /tmp
  {program} --connect anna@example.org

Settings: {settings}
Inside Ferro, F1 shows the help and F9 opens the menus.",
        version = describe_version(),
        settings = crate::config_folder().display(),
    )
}

/// The whole path of a folder. The panel tells the person if it does not exist.
pub fn find_folder(path: &Path) -> PathBuf {
    crate::sys::find_folder(path).unwrap_or_else(|| path.to_path_buf())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn read_all(arguments: &[&str]) -> Result<Request, String> {
        read("ferro", arguments.iter().map(OsString::from))
    }

    fn open(arguments: &[&str]) -> Opening {
        match read_all(arguments) {
            Ok(Request::Open(opening)) => opening,
            other => panic!("{other:?}"),
        }
    }

    fn print(argument: &str) -> String {
        match read_all(&[argument]) {
            Ok(Request::Print(text)) => text,
            other => panic!("{other:?}"),
        }
    }

    /// Scenario: Ask for help
    #[test]
    fn texts() {
        let help = print("--help");
        assert_eq!(help, print("-h"));
        for option in ["--connect", "--notes", "--licence", "--help", "--version", "Usage: ferro "]
        {
            assert!(help.contains(option), "{option}");
        }
        assert_eq!(read_all(&["--vscode-extension"]), Ok(Request::WriteExtension));
        assert!(help.lines().take(22).all(|line| line.chars().count() <= 90));
        assert!(print("--version").starts_with(&format!("Ferro {}, ", about::VERSION)));
        assert_eq!(print("-V"), print("--version"));
        assert!(print("--notes").contains(about::VERSION));
        assert!(print("--licence").starts_with("MIT License"));
        assert_eq!(print("--license"), print("--licence"));
    }

    /// Scenario: Folders at the start
    #[test]
    fn folders() {
        let dir = tempfile::tempdir().unwrap();
        let (left, right) = (dir.path().join("left"), dir.path().join("-right"));
        std::fs::create_dir(&left).unwrap();
        std::fs::create_dir(&right).unwrap();
        let (left, right) = (left.to_str().unwrap(), right.to_str().unwrap());
        let whole = |path: &str| crate::sys::find_folder(path.as_ref()).unwrap();
        assert_eq!(open(&[left, right]).folders, [whole(left), whole(right)]);
        assert_eq!(open(&[]), Opening::default());
        assert!(open(&["."]).folders[0].is_absolute());
        // A missing folder keeps its panel.
        let gone = dir.path().join("gone");
        let opening = open(&[gone.to_str().unwrap(), left]);
        assert!(opening.folders[0].ends_with("gone") && opening.folders[0].is_absolute());
        assert_eq!(opening.folders[1], whole(left));
        assert!(open(&["--", "-h"]).folders[0].ends_with("-h"));
    }

    /// Scenario: Wrong option
    #[test]
    fn mistakes() {
        for wrong in [
            &["--hlep"][..],
            &["-x"],
            &["-"],
            &["--help=yes"],
            &["--=x"],
            &["--connect"],
            &["--connect="],
            &["-c", " "],
            &["a", "b", "c"],
        ] {
            let error = read_all(wrong).unwrap_err();
            assert!(error.ends_with("ferro --help shows what is possible."), "{wrong:?}: {error}");
        }
        assert!(read_all(&["--hlep"]).unwrap_err().contains("There is no option --hlep."));
    }

    #[test]
    fn servers() {
        for arguments in [&["-c", "Web server"][..], &["--connect", "Web server"]] {
            assert_eq!(open(arguments).server.as_deref(), Some("Web server"));
        }
        assert!(open(&["--share", "-c", "x"]).shares && !open(&["-c", "x"]).shares);
        let opening = open(&["--connect=anna@example.org/a=b", "."]);
        assert_eq!(opening.server.as_deref(), Some("anna@example.org/a=b"));
        assert_eq!(opening.folders.len(), 1);
    }
}
