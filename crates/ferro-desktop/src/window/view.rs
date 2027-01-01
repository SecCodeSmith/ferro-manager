//! Looking into a file, and opening it in the editor of the person.

use std::path::Path;

use super::*;

const ONLY_BEGINNING: &str = "The file is large. This is the first megabyte of it.";

impl App {
    /// The selected file, or nothing after telling the person why not.
    fn choose_file(&self) -> Option<Place> {
        let place = self.active_panel().place();
        let chosen = text::choose_file(&place, self.active_panel().selected());
        let chosen = chosen.map(|path| place.with_path(path));
        chosen.map_err(|reason| self.show_note(&reason, None)).ok()
    }

    pub(super) fn view_file(self: &Rc<Self>) {
        let Some(file) = self.choose_file() else { return };
        let app = Rc::clone(self);
        glib::spawn_future_local(async move {
            let used = file.clone();
            let work = move || text::read_beginning(&used);
            let read = if file.is_local() {
                let read = gio::spawn_blocking(work).await;
                read.unwrap_or_else(|_| Err("The file cannot be read.".into()))
            } else {
                let title = format!("Getting {}", format::name(&file.path));
                match app.wait_for(&title, move || Ok(work())).await {
                    Some(read) => read.unwrap_or_else(|e| Err(e.to_string())),
                    None => return,
                }
            };
            match read {
                // Another question may be open by now.
                Ok(_) if app.sheets.is_open() => {}
                Ok(beginning) => app.show_text(file, &beginning),
                Err(reason) => app.show_note(&reason, None),
            }
        });
    }

    fn show_text(self: &Rc<Self>, file: Place, beginning: &text::Beginning) {
        let remark = if beginning.has_more { ONLY_BEGINNING } else { "" };
        let mut sheet = Sheet::new(&format::name(&file.path), remark);
        let view = gtk::TextView::builder().editable(false).monospace(true).accepts_tab(false);
        let view = view.wrap_mode(gtk::WrapMode::WordChar).build();
        let buffer = view.buffer();
        buffer.set_text(&beginning.text);
        buffer.place_cursor(&buffer.start_iter());
        // As large as the window allows, and never larger.
        let room = |size: i32, border: i32, least: i32| (size - border).clamp(least, 1000);
        let scroll = gtk::ScrolledWindow::builder()
            .child(&view)
            .css_classes(["page"])
            .width_request(room(self.window.width(), 160, 320))
            .height_request(room(self.window.height(), 260, 160));
        sheet.add(&scroll.build());
        sheet.button(&self.sheets, "Close", Look::Main, || {});
        let edit = weak_call(self, move |app| app.open_in_editor(&file));
        sheet.button(&self.sheets, "Edit", Look::Plain, edit);
        // The arrow keys scroll at once.
        sheet.focus_on(&view);
        self.sheets.show(sheet);
    }

    pub(super) fn edit_file(self: &Rc<Self>) {
        if let Some(file) = self.choose_file() {
            self.open_in_editor(&file);
        }
    }

    fn open_in_editor(self: &Rc<Self>, file: &Place) {
        match &file.server {
            Some(server) => self.edit_server_file(Arc::clone(server), file.path.clone()),
            None => match self.start_editor(&file.path) {
                Ok(name) => self.show_note(&format!("Opened in {name}."), None),
                Err(reason) => self.show_note(&reason, None),
            },
        }
    }

    /// Starts the program that the desktop uses for texts, and returns its name.
    pub(super) fn start_editor(&self, path: &Path) -> Result<String, String> {
        let editor = gio::AppInfo::default_for_type("text/plain", false);
        let editor = editor.ok_or("No text editor was found. Install one to edit files.")?;
        let context = WidgetExt::display(&self.window).app_launch_context();
        let started = editor.launch(&[gio::File::for_path(path)], Some(&context));
        started.map_err(|e| format!("The editor did not start: {e}"))?;
        Ok(editor.name().into())
    }
}
