//! What the desktop app and the console app share: words, settings, command lines and folders.
#![allow(missing_docs)]

pub mod about;
pub mod arguments;
pub mod ask;
pub mod bindings;
#[cfg(windows)]
pub mod disks;
pub mod format;
pub mod list;
pub mod menu;
pub mod options;
pub mod pattern;
pub mod server;
pub mod shell;
mod sys;
pub mod text;
pub mod tools;
pub mod trail;
pub mod work;

use std::path::PathBuf;

/// The home folder of the person.
pub fn home() -> PathBuf {
    std::env::home_dir().filter(|home| home.is_absolute()).unwrap_or_else(|| sys::ROOT.into())
}

/// The folder for the settings of Ferro.
pub fn config_folder() -> PathBuf {
    sys::config_folder()
}

/// Whether the system is dark, or nothing if it does not say.
pub fn read_system_dark() -> Option<bool> {
    sys::read_system_dark()
}
