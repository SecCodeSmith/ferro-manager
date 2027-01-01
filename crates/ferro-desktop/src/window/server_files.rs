//! Editing files of a server. The editor gets a copy, and every time it saves, the change goes
//! back to the server.

use ferro_common::server::{self, Saving};
use ferro_remote::{SaveError, Stamp, WorkingCopy};

use super::*;

const LOOK_EVERY: Duration = Duration::from_secs(1);

/// A file that an editor has open. Nothing tells when the editor is closed.
pub(super) struct Edited {
    copy: WorkingCopy,
    /// What the last look found. An editor can need a moment to write everything.
    seen: Option<Stamp>,
    /// This version is not saved again until the person writes another one.
    left: Option<Stamp>,
}

impl Edited {
    /// It has a new version, which did not change since the last look.
    fn is_ready(&mut self) -> bool {
        let now = self.copy.stamp();
        let is_steady = now == self.seen;
        self.seen = now;
        is_steady && now != self.left && self.copy.has_changes()
    }
}

impl App {
    pub(super) fn edit_server_file(self: &Rc<Self>, server: Arc<Connection>, path: PathBuf) {
        let (app, name) = (Rc::clone(self), format::name(&path));
        let root = self.engine.state_dir().join("edit");
        glib::spawn_future_local(async move {
            let work = move || WorkingCopy::fetch(&server, &path, &root);
            let copy = match app.wait_for(&format!("Getting {name}"), work).await {
                Some(Ok(copy)) => copy,
                Some(Err(e)) => return app.show_error(&format!("{name} cannot be opened"), &e),
                None => return,
            };
            match system::start_editor(copy.local_path(), &app.window) {
                Ok(editor) => {
                    let text = format!("Opened in {editor}. {}", ask::SAVED_BY_ITSELF);
                    app.show_note(&text, None);
                    app.watch(Edited { seen: copy.stamp(), left: None, copy });
                }
                Err(reason) => app.show_note(&reason, None),
            }
        });
    }

    fn watch(self: &Rc<Self>, edited: Edited) {
        self.edited.borrow_mut().push(edited);
        if self.watching.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(LOOK_EVERY, move || match weak.upgrade() {
            Some(app) if !app.edited.borrow().is_empty() => {
                app.save_ready_files();
                glib::ControlFlow::Continue
            }
            Some(app) => {
                app.watching.set(false);
                glib::ControlFlow::Break
            }
            None => glib::ControlFlow::Break,
        });
    }

    fn save_ready_files(self: &Rc<Self>) {
        if self.holds_saving.get() {
            return;
        }
        let ready: Vec<_> = self.edited.borrow_mut().extract_if(.., Edited::is_ready).collect();
        for edited in ready {
            self.save_on_server(edited.copy, Saving::IfUnchanged);
        }
    }

    fn save_on_server(self: &Rc<Self>, mut copy: WorkingCopy, saving: Saving) {
        if copy.server().is_lost()
            && let Some(server) = self.opened_as(copy.server().profile())
        {
            copy.use_connection(server);
        }
        self.saving.set(self.saving.get() + 1);
        let app = Rc::clone(self);
        glib::spawn_future_local(async move {
            let work = move || {
                let result = saving.run(&mut copy);
                (copy, result)
            };
            let result = gio::spawn_blocking(work).await;
            app.saving.set(app.saving.get() - 1);
            let Ok((copy, result)) = result else { return };
            match result {
                Ok(()) => {
                    app.show_note(&server::describe_saved(&copy), None);
                    app.panels.iter().for_each(|panel| panel.refresh());
                    app.watch(Edited { seen: None, left: None, copy });
                }
                // The next look finds the rest.
                Err(SaveError::StillWriting) => {
                    app.watch(Edited { seen: None, left: None, copy });
                }
                Err(e) => app.ask_how_to_save(copy, &e),
            }
        });
    }

    /// Goes on watching, but leaves this version alone.
    fn leave_version(self: &Rc<Self>, copy: WorkingCopy) {
        let left = copy.stamp();
        self.watch(Edited { seen: left, left, copy });
    }

    fn ask_how_to_save(self: &Rc<Self>, copy: WorkingCopy, error: &SaveError) {
        let (title, text) = server::describe_problem(&copy, error);
        let mut sheet = Sheet::new(&title, &text);
        self.closes_after_saving.set(false);
        if copy.server().is_lost() {
            self.leave_version(copy);
            sheet.button(&self.sheets, "Close", Look::Main, || {});
            return self.sheets.show(sheet);
        }
        // Only one button is pressed, and it takes the copy.
        let copy = Rc::new(Cell::new(Some(copy)));
        self.undecided.set(true);
        let with_copy = |call: fn(&Rc<Self>, WorkingCopy)| {
            let copy = Rc::clone(&copy);
            weak_call(self, move |app| {
                app.undecided.set(false);
                if let Some(copy) = copy.take() {
                    call(app, copy);
                }
            })
        };
        sheet.button(&self.sheets, "Not now", Look::Plain, with_copy(Self::leave_version));
        if *error == SaveError::ServerChanged {
            let replace = with_copy(|app, copy| app.save_on_server(copy, Saving::Replace));
            sheet.button(&self.sheets, "Replace", Look::Danger, replace);
            let other = with_copy(|app, copy| app.save_on_server(copy, Saving::OtherName));
            sheet.button(&self.sheets, "Save under another name", Look::Main, other);
        } else {
            let again = with_copy(|app, copy| app.save_on_server(copy, Saving::IfUnchanged));
            sheet.button(&self.sheets, "Try again", Look::Main, again);
        }
        self.sheets.show(sheet);
    }

    /// Lets the files go back that waited for a connection to this server.
    pub(super) fn retry_waiting_files(&self, connection: &Connection) {
        let address = connection.profile().address();
        for edited in self.edited.borrow_mut().iter_mut() {
            if edited.copy.server().is_lost() && edited.copy.server().profile().address() == address
            {
                edited.left = None;
            }
        }
    }

    // ----- Closing -----

    fn has_unsaved_files(&self) -> bool {
        self.saving.get() > 0 || self.edited.borrow().iter().any(|e| e.copy.has_changes())
    }

    /// An editor can have a file of a server open, or a question about one waits.
    pub(super) fn has_open_files(&self) -> bool {
        self.saving.get() > 0 || self.undecided.get() || !self.edited.borrow().is_empty()
    }

    /// Ferro sees only what the editor has saved, so the person has to look there as well.
    pub(super) fn ask_about_open_files(self: &Rc<Self>) {
        // One question is enough, even if the window is closed again.
        if self.sheets.is_open() {
            return;
        }
        let mut names: Vec<_> =
            self.edited.borrow().iter().map(|e| server::file_name(&e.copy)).collect();
        names.sort();
        names.dedup();
        let files = if names.is_empty() { "A file".into() } else { names.join(", ") };
        let folder = format::folder(&self.engine.state_dir().join("edit"));
        let kept = self.has_unsaved_files().then_some(folder.as_str());
        let text = server::describe_closing(&files, kept);
        let mut sheet = Sheet::new("Save before Ferro closes?", &text);
        self.holds_saving.set(true);
        let stay = weak_call(self, |app| app.holds_saving.set(false));
        sheet.button(&self.sheets, "Keep open", Look::Plain, stay);
        let close = weak_call(self, Self::leave_files);
        sheet.button(&self.sheets, "Close without saving", Look::Plain, close);
        let save = weak_call(self, Self::save_and_close);
        sheet.button(&self.sheets, "Save and close", Look::Main, save);
        self.sheets.show(sheet);
    }

    fn save_and_close(self: &Rc<Self>) {
        for edited in self.edited.borrow_mut().iter_mut() {
            edited.left = None;
        }
        self.holds_saving.set(false);
        self.closes_after_saving.set(true);
        self.show_note("Saving your files before Ferro closes…", None);
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(100), move || match weak.upgrade() {
            // A problem has its own question, and Ferro stays open.
            Some(app) if !app.closes_after_saving.get() => glib::ControlFlow::Break,
            Some(app) if app.has_unsaved_files() => glib::ControlFlow::Continue,
            Some(app) => {
                app.closes_after_saving.set(false);
                app.leave_files();
                glib::ControlFlow::Break
            }
            None => glib::ControlFlow::Break,
        });
    }

    /// Closes the window, and leaves copies with changes where they are.
    fn leave_files(self: &Rc<Self>) {
        self.leaves_files.set(true);
        // A running job has its own question.
        self.closing.set(!self.is_busy());
        let weak = Rc::downgrade(self);
        // A file that is on its way arrives first.
        glib::timeout_add_local(Duration::from_millis(50), move || match weak.upgrade() {
            Some(app) if app.saving.get() > 0 => glib::ControlFlow::Continue,
            Some(app) => {
                app.window.close();
                // A question about a running job can keep the window open.
                app.leaves_files.set(false);
                app.holds_saving.set(false);
                glib::ControlFlow::Break
            }
            None => glib::ControlFlow::Break,
        });
    }
}
