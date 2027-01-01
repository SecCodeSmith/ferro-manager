//! Ferro in a terminal.
//!
//! `ferro-console [LEFT FOLDER] [RIGHT FOLDER]`

mod app;
mod dialog;
mod draw;
mod input;
mod panel;
#[cfg(test)]
#[path = "../../ferro-remote/tests/common/mod.rs"]
mod server;
mod sys;
mod terminal;

use std::process::ExitCode;

use ferro_core::{Config, Engine};

fn main() -> ExitCode {
    let folders: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some(option) = folders.iter().find(|text| text.as_encoded_bytes().starts_with(b"-")) {
        println!("{}", ferro_common::about::usage("ferro-console"));
        let known = ["--version", "-V", "--help", "-h"].iter().any(|known| option == known);
        return if known { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    // The folders stay right even if a relative one was given.
    let folders: Vec<_> =
        folders.iter().filter_map(|path| sys::find_folder(path.as_ref())).collect();
    let engine = match Config::from_env().and_then(Engine::open) {
        Ok(engine) => engine,
        Err(e) => {
            // Without the journal nothing can be undone or recovered, so no job may run.
            eprintln!("Ferro cannot start: {e}");
            return ExitCode::FAILURE;
        }
    };
    let ssh = ferro_common::home().join(".ssh");
    let app = app::App::new(engine, &ferro_common::config_folder(), ssh, &folders);
    match terminal::run(app) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Ferro cannot use this terminal: {e}");
            ExitCode::FAILURE
        }
    }
}
