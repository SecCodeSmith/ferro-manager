//! Forms for a new name: renaming, and creating a folder.

use std::path::Path;

use super::connections::Form;
use super::*;
use crate::sheet::Then;

impl App {
    pub(super) fn request_rename(self: &Rc<Self>) {
        if !self.active_panel().place().is_local() {
            return self.show_note(ask::NO_NAMES_ON_SERVER, None);
        }
        let source = match text::choose_one(self.active_panel().selected()) {
            Ok(path) => path,
            Err(reason) => return self.show_note(&reason, None),
        };
        let old = format::name(&source);
        // The ending stays when the person starts to write.
        let stem = if source.is_dir() { None } else { Path::new(&old).file_stem() };
        let chosen = stem.map_or(-1, |stem| stem.to_string_lossy().chars().count() as i32);
        let make = {
            let (source, old) = (source.clone(), old.clone());
            move |name: String| {
                let request = Request::Rename { source: source.clone(), name: (&name).into() };
                (name != old).then(|| (request, source.clone()))
            }
        };
        let form = ("New name", old.as_str(), chosen);
        self.ask_for_name(&format!("Rename {old}"), form, "Rename", make);
    }

    pub(super) fn request_new_folder(self: &Rc<Self>) {
        if !self.active_panel().place().is_local() {
            return self.show_note(ask::NO_NAMES_ON_SERVER, None);
        }
        let parent = self.active_panel().path();
        let title = format!("New folder in {}", format::folder(&parent));
        self.ask_for_name(&title, ("Name", "", 0), "Create", move |name| {
            let request = Request::NewFolder { parent: parent.clone(), name: (&name).into() };
            Some((request, parent.join(name)))
        });
    }

    /// Asks until the name can be used. `field` has its name, its text, and how many letters of it
    /// are selected. `make` gives nothing if there is nothing to do.
    fn ask_for_name(
        self: &Rc<Self>,
        title: &str,
        field: (&str, &str, i32),
        word: &str,
        make: impl Fn(String) -> Option<(Request, PathBuf)> + 'static,
    ) {
        let mut sheet = Sheet::new(title, "");
        let form = Form::new();
        let entry = form.entry(field.0, field.1, "");
        sheet.add(&form.grid);
        sheet.button(&self.sheets, "Cancel", Look::Plain, || {});
        let (app, written) = (Rc::clone(self), entry.clone());
        sheet.submit(&self.sheets, word, Look::Main, move || {
            let (app, job) = (Rc::clone(&app), make(written.text().into()));
            async move {
                let Some((request, source)) = job else { return Ok(Box::new(|| {}) as Then) };
                let (engine, target) = (app.engine.clone(), find_target(&request));
                match run_in_background(move || engine.plan(request)).await {
                    Ok(plan) => Ok(Box::new(move || {
                        app.follow_plan(plan, vec![source], target);
                    }) as Then),
                    Err(e) => Err(format::sentence(&e.to_string())),
                }
            }
        });
        sheet.focus_on(&entry);
        self.sheets.show(sheet);
        entry.select_region(0, field.2);
    }
}
