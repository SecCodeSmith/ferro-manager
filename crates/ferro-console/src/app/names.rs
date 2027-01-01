//! Forms for a new name: renaming, and creating a folder.

use ferro_common::server::change_names;
use ferro_common::work::find_target;
use ferro_core::Request;

use super::*;

impl App {
    pub(super) fn request_rename(&mut self) {
        let panel = self.active_panel();
        if panel.selected().len() > 1 {
            return self.start_tool("rename-many");
        }
        let place = panel.place.clone();
        match text::choose_one(panel.selected()) {
            Ok(path) => {
                let name = format::name(&path);
                self.ask_for_new_name(place.with_path(path), &name, "");
            }
            Err(reason) => self.show_note(&reason),
        }
    }

    fn ask_for_new_name(&mut self, item: Place, text: &str, error: &str) {
        let old = format::name(&item.path);
        let dialog = Dialog::new(&format!("Rename {old}"), "")
            .text("New name", text, "")
            .close("Cancel", Look::Plain)
            .button("Rename", Look::Main, move |app, dialog| {
                let name = dialog.value(0).to_string();
                if name == old {
                    return;
                }
                let (source, again) = (item.path.clone(), item.clone());
                let request = Request::Rename { source, name: (&name).into() };
                app.plan_new_name(request, item.clone(), move |app, error| {
                    app.ask_for_new_name(again, &name, error);
                });
            });
        self.show_form_again(dialog, error);
    }

    pub(super) fn request_new_folder(&mut self) {
        let place = self.active_panel().place.clone();
        self.ask_for_folder_name(place, "", "");
    }

    fn ask_for_folder_name(&mut self, parent: Place, text: &str, error: &str) {
        let dialog = Dialog::new(&format!("New folder in {}", ask::place_path(&parent)), "")
            .text("Name", text, "")
            .close("Cancel", Look::Plain)
            .button("Create", Look::Main, move |app, dialog| {
                let (name, again) = (dialog.value(0).to_string(), parent.clone());
                let item = parent.with_path(parent.path.join(&name));
                let folder = parent.path.clone();
                let request = Request::NewFolder { parent: folder, name: (&name).into() };
                app.plan_new_name(request, item, move |app, error| {
                    app.ask_for_folder_name(again, &name, error);
                });
            });
        self.show_form_again(dialog, error);
    }

    /// Starts the job, or asks for the name again if it cannot be used.
    fn plan_new_name(
        &mut self,
        request: Request,
        item: Place,
        ask_again: impl FnOnce(&mut App, &str) + Send + 'static,
    ) {
        if let Some(server) = item.server {
            return self.run_in_background(
                move || (change_names(&server, &request), server),
                move |app, (result, server)| match result {
                    Ok((path, text)) => app.show_new_name(&Place::on(&server, path), &text),
                    Err(e) => ask_again(app, &format::sentence(&e.to_string())),
                },
            );
        }
        let (engine, target) = (self.engine.clone(), find_target(&request));
        self.run_in_background(
            move || engine.plan(request),
            move |app, plan| match plan {
                Ok(plan) => app.follow_plan(plan, vec![item.path], target),
                Err(e) => ask_again(app, &format::sentence(&e.to_string())),
            },
        );
    }

    fn show_new_name(&mut self, item: &Place, text: &str) {
        self.active_panel().picked.clear();
        self.panels.iter_mut().for_each(Panel::refresh);
        self.active_panel().show_item(item);
        self.show_note(text);
    }
}
