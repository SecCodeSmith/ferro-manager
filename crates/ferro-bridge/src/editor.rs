//! Opens folders of servers in VS Code.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use ferro_remote::Connection;

use crate::Sharing;
use crate::sys::{self, EDITORS, run};
use crate::words::encode;
use crate::zip::pack;

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The name of the extension in VS Code.
const EXTENSION: &str = "seccodesmith.ferro-servers";
/// The files of the extension have this in place of the version.
const ANY_VERSION: &str = "0.0.0-ferro";
/// Starting VS Code for the first time is slow.
const LIMIT: Duration = Duration::from_secs(90);

const FILES: &[(&str, &str)] = &[
    ("[Content_Types].xml", include_str!("../vscode/content-types.xml")),
    ("extension.vsixmanifest", include_str!("../vscode/manifest.xml")),
    ("extension/package.json", include_str!("../vscode/package.json")),
    ("extension/extension.js", include_str!("../vscode/extension.js")),
    ("extension/ferro.js", include_str!("../vscode/ferro.js")),
    ("extension/files.js", include_str!("../vscode/files.js")),
    ("extension/player.js", include_str!("../vscode/player.js")),
    ("extension/readme.md", include_str!("../vscode/README.md")),
    ("extension/LICENSE.txt", include_str!("../../../LICENSE")),
];

/// The extension as a `.vsix` file.
pub fn build_extension() -> Vec<u8> {
    let files = FILES.iter().map(|(name, text)| (*name, text.replace(ANY_VERSION, VERSION)));
    let files: Vec<_> = files.collect();
    let files: Vec<_> = files.iter().map(|(name, text)| (*name, text.as_bytes())).collect();
    pack(&files)
}

/// VS Code, or one of its free builds.
#[derive(Debug, Clone)]
pub struct Editor {
    program: PathBuf,
    first: &'static [&'static str],
}

impl Editor {
    /// The first one that is installed. This can take a moment.
    pub fn find() -> Result<Self, String> {
        let found = EDITORS
            .iter()
            .find_map(|words| Some(Self { program: sys::find_editor(words)?, first: &words[1..] }));
        found.ok_or_else(|| "VS Code was not found. Ferro looks for the command code.".into())
    }

    fn run(&self, words: &[&str]) -> Result<String, String> {
        let mut command = Command::new(&self.program);
        command.args(self.first).args(words);
        run(command, LIMIT)
    }

    /// Whether the extension is there. An older one is renewed.
    pub fn is_ready(&self, sharing: &Sharing) -> Result<bool, String> {
        let list = self.run(&["--list-extensions", "--show-versions"])?;
        let version = list.lines().find_map(|line| {
            let (name, version) = line.trim().split_once('@')?;
            name.eq_ignore_ascii_case(EXTENSION).then_some(version)
        });
        match version {
            None => return Ok(false),
            Some(VERSION) => {}
            Some(_) => self.install(sharing)?,
        }
        Ok(true)
    }

    /// Adds the extension of Ferro to VS Code.
    pub fn install(&self, sharing: &Sharing) -> Result<(), String> {
        let fail = |e: std::io::Error| format!("The extension cannot be written: {e}");
        sys::make_private_folder(&sharing.folder).map_err(fail)?;
        let path = sharing.folder.join("ferro-servers.vsix");
        std::fs::write(&path, build_extension()).map_err(fail)?;
        let result = match path.to_str() {
            Some(path) => self.run(&["--install-extension", path, "--force"]).map(drop),
            None => Err("The extension is in a folder with unknown characters.".into()),
        };
        let _ = std::fs::remove_file(path);
        result
    }

    /// Opens a folder of a server that is shared.
    pub fn open(&self, server: &Connection, folder: &Path) -> Result<(), String> {
        self.run(&["--folder-uri", &write_folder_address(server, folder)?]).map(drop)
    }

    pub fn open_local(&self, folder: &Path) -> Result<(), String> {
        let mut command = Command::new(&self.program);
        command.args(self.first).arg(folder);
        run(command, LIMIT).map(drop)
    }
}

/// The address of a folder in VS Code.
fn write_folder_address(server: &Connection, folder: &Path) -> Result<String, String> {
    let path = Connection::write_path(folder).ok_or("This folder has unknown characters.")?;
    Ok(format!("ferro://{}{}", encode(&server.profile().address()), encode(&path)))
}
