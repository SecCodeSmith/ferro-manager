//! Ferro in a terminal.
//!
//! `ferro-console --help` shows the arguments.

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

use std::io::Write;
use std::process::ExitCode;

use ferro_common::arguments::{self, Request};
use ferro_core::{Config, Engine};

fn main() -> ExitCode {
    let opening = match arguments::read("ferro-console", std::env::args_os().skip(1)) {
        Ok(Request::Open(opening)) => opening,
        Ok(Request::Print(text)) => {
            // The program that reads the text can close early, such as `head`.
            let _ = writeln!(std::io::stdout(), "{text}");
            return ExitCode::SUCCESS;
        }
        Err(problem) => {
            eprintln!("{problem}");
            return ExitCode::from(2);
        }
    };
    let engine = match Config::from_env().and_then(Engine::open) {
        Ok(engine) => engine,
        Err(e) => {
            // Without the journal nothing can be undone or recovered, so no job may run.
            eprintln!("Ferro cannot start: {e}");
            return ExitCode::FAILURE;
        }
    };
    let ssh = ferro_common::home().join(".ssh");
    let mut app = app::App::new(engine, &ferro_common::config_folder(), ssh, &opening.folders);
    if let Some(server) = &opening.server {
        app.open_server(server);
    }
    match terminal::run(app) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Ferro cannot use this terminal: {e}");
            ExitCode::FAILURE
        }
    }
}
