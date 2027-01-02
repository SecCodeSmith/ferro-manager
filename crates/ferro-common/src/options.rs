//! The settings of the app, in `settings.toml`.

use std::io::Write;
use std::path::{Path, PathBuf};

use ferro_core::Answer;
use ferro_remote::Place;
use serde::{Deserialize, Serialize};

use crate::bindings::ChangedKeys;
use crate::tools::archive::folder_outside;
use crate::tools::favourites::Favourites;

/// What happens with a name that is in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Conflict {
    #[default]
    Ask,
    Skip,
    KeepBoth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Colours {
    /// Dark if the system is dark.
    #[default]
    System,
    Light,
    Dark,
}

impl Colours {
    pub const NAMES: [&str; 3] = ["Like the system", "Light", "Dark"];
    const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    /// The place in `NAMES`.
    pub fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or_default()
    }

    pub fn is_dark(self, system: bool) -> bool {
        match self {
            Self::System => system,
            Self::Light => false,
            Self::Dark => true,
        }
    }

    /// The other colours. If the system has them too, Ferro follows it again.
    pub fn switch(self, system: bool) -> Self {
        match !self.is_dark(system) {
            dark if dark == system => Self::System,
            true => Self::Dark,
            false => Self::Light,
        }
    }
}

/// Every setting. A missing one has its default value, so old files keep working.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Options {
    // Copying and start
    pub conflict: Conflict,
    pub compare_copies: bool,
    pub remember_folders: bool,
    // File list
    pub hidden_files: bool,
    pub folders_first: bool,
    pub show_time: bool,
    pub insert_moves_down: bool,
    // Confirmation
    pub confirm_copy: bool,
    pub confirm_move: bool,
    pub confirm_trash: bool,
    pub confirm_exit: bool,
    // Sharing
    /// VS Code, drives and players may use the servers that are open.
    pub share_servers: bool,
    // Colours
    pub colours: Colours,
    /// How versions before 0.1.5 wrote it. Light was only the default there, and no wish.
    #[serde(skip_serializing)]
    dark: bool,
    // Layout
    pub key_bar: bool,
    /// One panel above the other.
    pub stacked: bool,
    /// The folders of the last time, left and right.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<PathBuf>,
    /// The keys that are not the default ones.
    #[serde(skip_serializing_if = "ChangedKeys::is_empty")]
    pub keys: ChangedKeys,
    /// The folders that the person wants to find again.
    #[serde(skip_serializing_if = "Favourites::is_empty")]
    pub favourites: Favourites,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            conflict: Conflict::Ask,
            compare_copies: false,
            remember_folders: false,
            hidden_files: false,
            folders_first: true,
            show_time: true,
            insert_moves_down: true,
            confirm_copy: false,
            confirm_move: false,
            confirm_trash: false,
            confirm_exit: false,
            share_servers: false,
            colours: Colours::System,
            dark: false,
            key_bar: true,
            stacked: false,
            folders: Vec::new(),
            keys: ChangedKeys::new(),
            favourites: Favourites::new(),
        }
    }
}

impl Options {
    /// The answer for all conflicts, or nothing if Ferro should ask.
    pub fn conflict_answer(&self) -> Option<Answer> {
        match self.conflict {
            Conflict::Ask => None,
            Conflict::Skip => Some(Answer::Skip),
            Conflict::KeepBoth => Some(Answer::KeepBoth),
        }
    }

    /// The choices for a new job of the library.
    pub fn job_options(&self) -> ferro_core::Options {
        ferro_core::Options {
            // Without this setting the library still checks moves between disks.
            verify: self.compare_copies.then_some(true),
            on_conflict: self.conflict_answer(),
            confirmed_items: None,
        }
    }

    /// The folder that a panel shows first: the given one, the one of last time, or home.
    pub fn start_folder(&self, index: usize, given: &[PathBuf]) -> PathBuf {
        let last = || {
            let path = self.folders.get(index).filter(|_| self.remember_folders);
            path.filter(|path| path.is_dir()).cloned()
        };
        given.get(index).cloned().or_else(last).unwrap_or_else(crate::home)
    }

    /// Remembers the folders for the next start. A panel with a server starts at home.
    pub fn save_folders(&mut self, places: [Place; 2], file: &Path) {
        if self.remember_folders {
            let folder = |place: Place| match place.server {
                Some(_) => crate::home(),
                None => folder_outside(place.path),
            };
            self.folders = places.map(folder).to_vec();
            // Another Ferro can have changed the other settings.
            if let Ok(mut saved) = Self::load(file) {
                saved.folders.clone_from(&self.folders);
                // The app is closing, so there is nobody to tell.
                let _ = saved.save(file);
            }
        }
    }

    /// Takes the favourites that another Ferro added or removed meanwhile.
    pub fn read_favourites(&mut self, file: &Path) {
        if file.exists()
            && let Ok(saved) = Self::load(file)
        {
            self.favourites = saved.favourites;
        }
    }

    /// Reads the file. A missing file means the default values.
    pub fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let mut options: Self =
                    toml::from_str(&text).map_err(|e| e.message().to_string())?;
                if std::mem::take(&mut options.dark) && options.colours == Colours::System {
                    options.colours = Colours::Dark;
                }
                Ok(options)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
        }
    }

    /// Replaces the file in one step. A file that cannot be understood is never overwritten.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        Self::load(path)?;
        let text = toml::to_string(self).map_err(|e| e.to_string())?;
        let part = path.with_extension(format!("{}.part", std::process::id()));
        let write = || {
            std::fs::create_dir_all(path.parent().unwrap_or(Path::new(crate::sys::ROOT)))?;
            let mut file = crate::sys::create_private_file(&part)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            std::fs::rename(&part, path)
        };
        write().map_err(|e: std::io::Error| e.to_string())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("ferro-options-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    /// Scenario: Settings are kept
    #[test]
    fn kept() {
        let folder = folder("kept");
        let path = folder.join("new/settings.toml");
        assert_eq!(Options::load(&path).unwrap(), Options::default());
        let options = Options {
            conflict: Conflict::KeepBoth,
            colours: Colours::Light,
            folders: vec!["/srv".into(), "/home".into()],
            keys: ChangedKeys::from([("copy".into(), vec!["Ctrl+D".into()])]),
            favourites: [("My web".into(), vec!["/srv".into(), "Web server".into()])].into(),
            ..Options::default()
        };
        options.save(&path).unwrap();
        assert_eq!(Options::load(&path).unwrap(), options);
        assert_eq!(std::fs::read_dir(folder.join("new")).unwrap().count(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Scenario: Two windows of Ferro
    #[test]
    fn two_apps() {
        let folder = folder("two");
        let path = folder.join("settings.toml");
        let favourite = |name: &str| (name.to_string(), vec!["/srv".to_string()]);
        let mut first = Options { remember_folders: true, ..Options::default() };
        first.save(&path).unwrap();
        let mut second = Options::load(&path).unwrap();
        second.favourites = [favourite("Work")].into();
        second.hidden_files = true;
        second.save(&path).unwrap();

        first.save_folders([Place::local("/a"), Place::local("/b")], &path);
        let saved = Options::load(&path).unwrap();
        assert_eq!((&saved.favourites, saved.hidden_files), (&second.favourites, true));
        assert_eq!(saved.folders, [PathBuf::from("/a"), "/b".into()]);
        first.read_favourites(&path);
        assert_eq!(first.favourites, second.favourites);
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Scenario: Settings of another version
    /// Scenario: Settings without favourites
    #[test]
    fn other_version() {
        let folder = folder("version");
        let path = folder.join("settings.toml");
        std::fs::write(&path, "dark = true\nfrom-the-future = 3\n").unwrap();
        let expected = Options { colours: Colours::Dark, ..Options::default() };
        assert_eq!(Options::load(&path).unwrap(), expected);
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Scenario: Choose the colours
    #[test]
    fn colours() {
        use Colours::{Dark, Light, System};
        for (index, colours) in [System, Light, Dark].into_iter().enumerate() {
            assert_eq!((colours.index(), Colours::from_index(index)), (index, colours));
        }
        assert!(System.is_dark(true) && !System.is_dark(false));
        assert!(Dark.is_dark(false) && !Light.is_dark(true));
        for system in [false, true] {
            let other = System.switch(system);
            assert_eq!(other, if system { Light } else { Dark });
            assert_eq!(other.switch(system), System);
        }
    }

    /// Scenario: Damaged settings
    #[test]
    fn damaged() {
        let folder = folder("damaged");
        let path = folder.join("settings.toml");
        std::fs::write(&path, "dark = maybe").unwrap();
        assert!(Options::load(&path).is_err());
        assert!(Options::default().save(&path).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "dark = maybe");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
