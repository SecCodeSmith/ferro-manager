//! Viewing and editing files of a server. The program gets a copy, and changes go back.

use std::cell::Cell;
use std::rc::Rc;

use ferro_common::server;

use super::*;

impl App {
    /// Gets the file, and then gives it to a program in the terminal.
    pub(super) fn show_server_file(
        &mut self,
        server: &Arc<Connection>,
        path: PathBuf,
        program: String,
    ) {
        let name = format::name(&path);
        let (server, root) = (Arc::clone(server), self.engine.state_dir().join("edit"));
        self.wait_for(
            &format!("Getting {name}"),
            move || WorkingCopy::fetch(&server, &path, &root),
            move |app, copy| match copy {
                Ok(copy) => app.open_copy(copy, &program),
                Err(e) => app.show_error(&format!("{name} cannot be opened"), &e),
            },
        );
    }

    fn open_copy(&mut self, copy: WorkingCopy, program: &str) {
        let path = copy.local_path();
        let line = sys::write_line_for_copy(program, &shell::quote_word(&path.to_string_lossy()));
        self.outside = Some(Outside::Run(line, path.parent().unwrap_or(path).into()));
        self.opened = Some(copy);
    }

    /// Sends an edited file back. It cannot be cancelled, because half a file helps nobody.
    pub(super) fn save_on_server(&mut self, mut copy: WorkingCopy, saving: Saving) {
        if copy.server().is_lost()
            && let Some(server) = self.opened_as(copy.server().profile())
        {
            copy.use_connection(server);
        }
        self.saving += 1;
        self.show_note(&format!("Saving {} on the server…", server::file_name(&copy)));
        self.run_in_background(
            move || {
                let result = saving.run(&mut copy);
                (copy, result)
            },
            |app, (copy, result)| {
                app.saving -= 1;
                match result {
                    Ok(()) => app.show_note(&server::describe_saved(&copy)),
                    Err(e) => app.ask_how_to_save(copy, &e),
                }
                app.panels.iter_mut().for_each(Panel::refresh);
            },
        );
    }

    /// Saves what waited for a connection to this server.
    pub(super) fn save_waiting_files(&mut self, server: &Arc<Connection>) {
        let address = server.profile().address();
        let is_there = |copy: &mut WorkingCopy| copy.server().profile().address() == address;
        let waiting: Vec<_> = self.unsaved.extract_if(.., is_there).collect();
        for copy in waiting {
            self.save_on_server(copy, Saving::IfUnchanged);
        }
    }

    fn ask_how_to_save(&mut self, copy: WorkingCopy, error: &SaveError) {
        let (title, text) = server::describe_problem(&copy, error);
        self.note = None;
        if copy.server().is_lost() {
            self.unsaved.push(copy);
            let dialog = Dialog::new(&title, &text).close("Close", Look::Main);
            return self.queue_dialog(dialog.start());
        }
        // Only one button is pressed, and it takes the copy.
        let copy = Rc::new(Cell::new(Some(copy)));
        let save = |saving| {
            let copy = Rc::clone(&copy);
            move |app: &mut App, _| {
                if let Some(copy) = copy.take() {
                    app.save_on_server(copy, saving);
                }
            }
        };
        let dialog = Dialog::new(&title, &text).close("Not now", Look::Plain);
        let dialog = if *error == SaveError::ServerChanged {
            dialog.button("Replace", Look::Danger, save(Saving::Replace)).button(
                "Save under another name",
                Look::Main,
                save(Saving::OtherName),
            )
        } else {
            dialog.button("Try again", Look::Main, save(Saving::IfUnchanged))
        };
        self.queue_dialog(dialog.start_main());
    }
}
