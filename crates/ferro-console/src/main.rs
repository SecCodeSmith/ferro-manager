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

use ferro_bridge::Sharing;
use ferro_common::arguments::{self, Request};
use ferro_common::tools::archive;
use ferro_core::{Config, Engine};

fn main() -> ExitCode {
    let opening = match arguments::read("ferro-console", std::env::args_os().skip(1)) {
        Ok(Request::Open(opening)) => opening,
        Ok(Request::Print(text)) => {
            // The program that reads the text can close early, such as `head`.
            let _ = writeln!(std::io::stdout(), "{text}");
            return ExitCode::SUCCESS;
        }
        Ok(Request::WriteExtension) => {
            return match std::io::stdout().write_all(&ferro_bridge::build_extension()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(_) => ExitCode::FAILURE,
            };
        }
        Err(problem) => {
            eprintln!("{problem}");
            return ExitCode::from(2);
        }
    };
    let (state, engine) = match Config::from_env()
        .and_then(|config| Ok((config.state_dir.clone(), Engine::open(config)?)))
    {
        Ok(started) => started,
        Err(e) => {
            // Without the journal nothing can be undone or recovered, so no job may run.
            eprintln!("Ferro cannot start: {e}");
            return ExitCode::FAILURE;
        }
    };
    let ssh = ferro_common::home().join(".ssh");
    let mut app = app::App::new(engine, &ferro_common::config_folder(), ssh, &opening.folders);
    app.share_through(Sharing::new(&state), opening.shares);
    if let Some(server) = &opening.server {
        app.open_server(server);
    }
    archive::remove_leftovers(&state);
    let result = terminal::run(app);
    archive::close(&state);
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Ferro cannot use this terminal: {e}");
            ExitCode::FAILURE
        }
    }
}
