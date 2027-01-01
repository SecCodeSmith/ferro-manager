//! Shows the functions that both apps share, see `ferro_common::tools`.

use std::collections::HashSet;
use std::ffi::OsString;

use ferro_common::tools::{self, Answer, Answers, Context, Form, Next, Watch, Work};

use super::*;
use crate::dialog::Field;

/// Work that runs, and its window.
pub(super) struct Shown {
    watch: Arc<Watch>,
    dialog: u64,
}

fn read_answers(dialog: &Dialog) -> Answers {
    let read = |field: &Field| match field {
        Field::Text { input, .. } => Answer::Text(input.text().into()),
        Field::Check { on, .. } => Answer::On(*on),
        Field::Choice { at, .. } | Field::List { at, .. } => Answer::At(*at),
        Field::Table { .. } | Field::Facts { .. } => Answer::Nothing,
    };
    Answers(dialog.fields.iter().map(read).collect())
}

impl App {
    fn context(&self) -> Context {
        Context {
            here: self.panels[self.active].view(),
            other: self.panels[1 - self.active].view(),
            options: self.options.clone(),
            state: self.engine.state_dir().into(),
        }
    }

    pub(super) fn start_tool(&mut self, command: &str) {
        match tools::start(command, &self.context()) {
            Some(next) => self.follow(next),
            None => debug_assert!(false, "unknown command {command}"),
        }
    }

    /// Does what a function wants next.
    pub(super) fn follow(&mut self, next: Next) {
        match next {
            Next::Nothing => {}
            // Only a button has a form to show again.
            Next::Note(text) | Next::Again(text) => self.show_note(&text),
            Next::Ask(form) => self.show_form(form),
            Next::Work(work) => self.start_work(work),
            Next::Open(place) => self.active_panel().open_place(place),
            Next::ShowItem(item) => self.active_panel().open_item(&item),
            Next::OpenSaved { server, path } => {
                self.goal = Some((server.clone(), path));
                self.open_saved(&server);
            }
            Next::Mark { here, other, note } => {
                self.active_panel().mark(here);
                if let Some(other) = other {
                    self.other_panel().mark(other);
                }
                self.show_note(&note);
            }
            Next::Filter(filter) => self.active_panel().use_filter(filter),
            Next::Sizes { place, sizes, note } => {
                let panels = self.panels.iter_mut().filter(|panel| panel.place == place);
                panels.for_each(|panel| panel.use_sizes(sizes.clone()));
                self.show_note(&note);
            }
            Next::Run(request, sources) => self.plan_job(request, sources),
            Next::Done(text) => {
                self.show_note(&text);
                self.panels.iter_mut().for_each(Panel::refresh);
            }
            Next::Renamed { folder, names, note } => {
                self.show_note(&note);
                self.active_panel().picked.clear();
                self.show_renamed(&folder, names);
            }
            Next::Change(change, note) => {
                self.change_options(change);
                self.show_note(&note);
            }
        }
    }

    /// Reads both panels again after several items got new names.
    pub(super) fn show_renamed(&mut self, folder: &Place, names: HashSet<OsString>) {
        self.other_panel().refresh();
        self.active_panel().show_renamed(folder, names);
    }

    fn show_form(&mut self, form: Form) {
        let mut dialog = Dialog::new(&form.title, &form.text);
        for field in form.fields {
            dialog = match field {
                tools::Field::Text { name, value, hint } => dialog.text(&name, &value, &hint),
                tools::Field::Check { name, on } => dialog.check(&name, on),
                tools::Field::Choice { name, values, at } => dialog.choice(&name, values, at),
                // Without rows the numbers of the other fields would change.
                tools::Field::List { rows } => dialog.field(Field::List { rows, at: 0 }),
                tools::Field::Facts { rows } => dialog.field(Field::Facts { rows, at: 0 }),
            };
        }
        dialog = dialog.close(form.close, Look::Plain);
        for button in form.buttons {
            let call = button.call;
            dialog = dialog.button(&button.name, button.look, move |app, dialog| {
                match call(&read_answers(&dialog)) {
                    Next::Again(reason) => app.show_form_again(dialog, &reason),
                    next => app.follow(next),
                }
            });
        }
        self.show_dialog(dialog.start());
    }

    fn start_work(&mut self, work: Work) {
        let watch = Arc::new(Watch::default());
        let (stopped, keeps) = (Arc::clone(&watch), work.keeps_partial);
        let dialog = Dialog::new(&work.title, "");
        let dialog = dialog.button(work.stop, Look::Plain, move |app, mut dialog| {
            stopped.stop();
            if keeps {
                dialog.text = "Stopping…".into();
                // The result comes at once.
                let id = app.show_dialog(dialog);
                app.work.iter_mut().for_each(|work| work.dialog = id);
            }
        });
        let dialog = self.show_dialog(dialog.start());
        self.work = Some(Shown { watch: Arc::clone(&watch), dialog });
        let run = work.run;
        self.run_in_background(
            move || (run(&watch), watch),
            move |app, (next, watch)| {
                let is_mine = |shown: &Shown| Arc::ptr_eq(&shown.watch, &watch);
                if let Some(shown) = app.work.take_if(|shown| is_mine(shown)) {
                    app.dialogs.retain(|dialog| dialog.id != shown.dialog);
                }
                if keeps || !watch.is_stopped() {
                    app.follow(next);
                }
            },
        );
    }

    pub(super) fn show_work_progress(&mut self) {
        let Some(Shown { watch, dialog }) = &self.work else { return };
        if let Some(dialog) = self.dialogs.iter_mut().find(|shown| shown.id == *dialog)
            && !watch.is_stopped()
        {
            dialog.text = watch.text();
        }
    }

    /// Lets the next letters find a name in the active panel.
    pub(super) fn start_jump(&mut self) {
        self.show_note("This function is not ready yet.");
    }
}
