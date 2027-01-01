//! Forms for a new name: renaming, and creating a folder.

use ferro_common::work::find_target;
use ferro_core::Request;

use super::*;

impl App {
    pub(super) fn request_rename(&mut self) {
        let panel = self.active_panel();
        if !panel.place.is_local() {
            return self.show_note(ask::NO_NAMES_ON_SERVER);
        }
        match text::choose_one(panel.selected()) {
            Ok(path) => {
                let name = format::name(&path);
                self.ask_for_new_name(path, &name, "");
            }
            Err(reason) => self.show_note(&reason),
        }
    }

    fn ask_for_new_name(&mut self, source: PathBuf, text: &str, error: &str) {
        let old = format::name(&source);
        let dialog = Dialog::new(&format!("Rename {old}"), "")
            .text("New name", text, "")
            .close("Cancel", Look::Plain)
            .button("Rename", Look::Main, move |app, dialog| {
                let name = dialog.value(0).to_string();
                if name == old {
                    return;
                }
                let (source, again) = (source.clone(), source.clone());
                let request = Request::Rename { source: source.clone(), name: (&name).into() };
                app.plan_new_name(request, source, move |app, error| {
                    app.ask_for_new_name(again, &name, error);
                });
            });
        self.show_form_again(dialog, error);
    }

    pub(super) fn request_new_folder(&mut self) {
        let place = self.active_panel().place.clone();
        if !place.is_local() {
            return self.show_note(ask::NO_NAMES_ON_SERVER);
        }
        self.ask_for_folder_name(place.path, "", "");
    }

    fn ask_for_folder_name(&mut self, parent: PathBuf, text: &str, error: &str) {
        let dialog = Dialog::new(&format!("New folder in {}", format::folder(&parent)), "")
            .text("Name", text, "")
            .close("Cancel", Look::Plain)
            .button("Create", Look::Main, move |app, dialog| {
                let (name, again) = (dialog.value(0).to_string(), parent.clone());
                let path = parent.join(&name);
                let request = Request::NewFolder { parent: parent.clone(), name: (&name).into() };
                app.plan_new_name(request, path, move |app, error| {
                    app.ask_for_folder_name(again, &name, error);
                });
            });
        self.show_form_again(dialog, error);
    }

    /// Starts the job, or asks for the name again if it cannot be used.
    fn plan_new_name(
        &mut self,
        request: Request,
        source: PathBuf,
        ask_again: impl FnOnce(&mut App, &str) + Send + 'static,
    ) {
        let (engine, target) = (self.engine.clone(), find_target(&request));
        self.run_in_background(
            move || engine.plan(request),
            move |app, plan| match plan {
                Ok(plan) => app.follow_plan(plan, vec![source], target),
                Err(e) => ask_again(app, &format::sentence(&e.to_string())),
            },
        );
    }
}
