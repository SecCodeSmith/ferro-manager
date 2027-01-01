//! What the desktop app and the console app share: words, settings, command lines and folders.
#![allow(missing_docs)]

pub mod about;
pub mod ask;
pub mod bindings;
pub mod format;
pub mod list;
pub mod menu;
pub mod options;
pub mod server;
pub mod shell;
pub mod text;
pub mod trail;
pub mod work;

use std::path::PathBuf;

/// The home folder of the person.
pub fn home() -> PathBuf {
    std::env::home_dir().filter(|home| home.is_absolute()).unwrap_or_else(|| "/".into())
}

/// The folder for the settings of Ferro.
pub fn config_folder() -> PathBuf {
    let folder = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    folder.filter(|path| path.is_absolute()).unwrap_or_else(|| home().join(".config")).join("ferro")
}
