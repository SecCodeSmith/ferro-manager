//! Looking into a file, and opening it in the editor of the person.

use std::path::Path;

use super::*;

const ONLY_BEGINNING: &str = "The file is large. This is the first megabyte of it.";

impl App {
    /// The selected file, or nothing after telling the person why not.
    fn choose_file(&self) -> Option<PathBuf> {
        let panel = self.active_panel();
        let chosen = text::choose_file(&panel.place(), panel.selected());
        chosen.map_err(|reason| self.show_note(&reason, None)).ok()
    }

    pub(super) fn view_file(self: &Rc<Self>) {
        let Some(path) = self.choose_file() else { return };
        let (app, file) = (Rc::clone(self), path.clone());
        glib::spawn_future_local(async move {
            let read = gio::spawn_blocking(move || text::read_beginning(&file)).await;
            match read.unwrap_or_else(|_| Err("The file cannot be read.".into())) {
                // Another question may be open by now.
                Ok(_) if app.sheets.is_open() => {}
                Ok(beginning) => app.show_text(path, &beginning),
                Err(reason) => app.show_note(&reason, None),
            }
        });
    }

    fn show_text(self: &Rc<Self>, path: PathBuf, beginning: &text::Beginning) {
        let remark = if beginning.has_more { ONLY_BEGINNING } else { "" };
        let mut sheet = Sheet::new(&format::name(&path), remark);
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
        let edit = weak_call(self, move |app| app.open_in_editor(&path));
        sheet.button(&self.sheets, "Edit", Look::Plain, edit);
        // The arrow keys scroll at once.
        sheet.focus_on(&view);
        self.sheets.show(sheet);
    }

    pub(super) fn edit_file(self: &Rc<Self>) {
        if let Some(path) = self.choose_file() {
            self.open_in_editor(&path);
        }
    }

    /// Starts the program that the desktop uses for texts.
    fn open_in_editor(&self, path: &Path) {
        let Some(editor) = gio::AppInfo::default_for_type("text/plain", false) else {
            return self.show_note("No text editor was found. Install one to edit files.", None);
        };
        let context = WidgetExt::display(&self.window).app_launch_context();
        match editor.launch(&[gio::File::for_path(path)], Some(&context)) {
            Ok(()) => self.show_note(&format!("Opened in {}.", editor.name()), None),
            Err(e) => self.show_note(&format!("The editor did not start: {e}"), None),
        }
    }
}
