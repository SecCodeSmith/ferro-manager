//! Forms for a new name: renaming, and creating a folder.

use std::path::Path;

use ferro_common::server::change_names;

use super::connections::Form;
use super::*;
use crate::sheet::Then;

impl App {
    pub(super) fn request_rename(self: &Rc<Self>) {
        if self.active_panel().selected().len() > 1 {
            return self.start_tool("rename-many");
        }
        let server = self.active_panel().place().server;
        let source = match text::choose_one(self.active_panel().selected()) {
            Ok(path) => path,
            Err(reason) => return self.show_note(&reason, None),
        };
        let old = format::name(&source);
        // The ending stays when the person starts to write.
        let stem =
            if server.is_none() && source.is_dir() { None } else { Path::new(&old).file_stem() };
        let chosen = stem.map_or(-1, |stem| stem.to_string_lossy().chars().count() as i32);
        let make = {
            let (source, old) = (source.clone(), old.clone());
            move |name: String| {
                let request = Request::Rename { source: source.clone(), name: (&name).into() };
                (name != old).then(|| (request, source.clone()))
            }
        };
        let form = ("New name", old.as_str(), chosen);
        self.ask_for_name(&format!("Rename {old}"), form, "Rename", server, make);
    }

    pub(super) fn request_new_folder(self: &Rc<Self>) {
        let Place { server, path: parent } = self.active_panel().place();
        let title = format!("New folder in {}", ask::place_path(&self.active_panel().place()));
        self.ask_for_name(&title, ("Name", "", 0), "Create", server, move |name| {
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
        server: Option<Arc<Connection>>,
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
            let server = server.clone();
            async move {
                let Some((request, source)) = job else { return Ok(Box::new(|| {}) as Then) };
                if let Some(server) = server {
                    return app.change_names_on_server(server, request).await;
                }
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

    async fn change_names_on_server(
        self: &Rc<Self>,
        server: Arc<Connection>,
        request: Request,
    ) -> Result<Then, String> {
        let used = Arc::clone(&server);
        let result = run_in_background(move || change_names(&used, &request)).await;
        let (path, text) = result.map_err(|e| format::sentence(&e.to_string()))?;
        let app = Rc::clone(self);
        Ok(Box::new(move || {
            app.other_panel().refresh();
            app.active_panel().show_item(&Place::on(&server, path));
            app.show_note(&text, None);
        }))
    }
}
