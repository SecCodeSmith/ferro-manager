//! Opening files and folders, and moving the panels.

use ferro_bridge::media;
use ferro_common::tools::{Next, favourites};

use super::*;

pub(super) const NO_VIEWER: &str = "No viewer was found. Install less, or set PAGER.";
pub(super) const NO_EDITOR: &str = "No editor was found. Install one, or set EDITOR.";

impl App {
    pub(super) fn open_entry(&mut self) {
        let panel = self.active_panel();
        let Some(entry) = panel.entry(panel.cursor) else {
            return if panel.rows() > 0 {
                self.go_up()
            };
        };
        let path = panel.place.path.join(&entry.name);
        if entry.folder {
            panel.open_path(path);
        } else if archive::is_archive(&path) {
            let next = archive::open(&panel.place.with_path(path), self.engine.state_dir());
            self.follow(next);
        } else if !panel.place.is_local() && media::find_kind(&path).is_some() {
            let file = panel.place.with_path(path);
            self.show_media(file);
        } else if !panel.place.is_local() {
            self.show_note(ask::VIEW_OR_EDIT);
        } else if sys::has_desktop() {
            let check = archive::check_file(&path);
            if let Some((text, _)) = check {
                self.show_note(text);
            }
            if check.is_none_or(|(_, may_open)| may_open) {
                self.open_with_desktop(&path);
            }
        } else {
            self.show_file(text::find_viewer(), NO_VIEWER);
        }
    }

    /// Opens the folder above. Above the root of a disk there are the other disks.
    pub(super) fn go_up(&mut self) {
        let panel = self.active_panel();
        if panel.place.parent().is_some() {
            panel.go_up();
        } else if panel.has_up() {
            self.show_places(self.active);
        }
    }

    /// Gives the selected file to a program in the terminal.
    pub(super) fn show_file(&mut self, program: Option<String>, missing: &str) {
        let panel = self.active_panel();
        let (place, selected) = (panel.place.clone(), panel.selected());
        let path = match text::choose_file(&place, selected) {
            Ok(path) => path,
            Err(reason) => return self.show_note(&reason),
        };
        let Some(program) = program else { return self.show_note(missing) };
        // The bytes of a name that is no text would be lost in the line.
        let Some(name) = path.to_str() else {
            return self.show_note("Rename the file first: its name has unknown characters.");
        };
        if let Some(server) = place.server {
            return self.show_server_file(&server, path, program);
        }
        let line = format!("{program} {}", shell::quote_word(name));
        self.outside = Some(Outside::Run(line, shell::choose_folder(&place.path)));
    }

    pub(super) fn open_with_desktop(&mut self, path: &Path) {
        self.give_to_desktop(path.into(), format::name(path));
    }

    /// Opens an address in the browser. `name` is the one for people.
    pub(super) fn open_address(&mut self, address: String, name: String) {
        self.give_to_desktop(address.into(), name);
    }

    fn give_to_desktop(&mut self, path: PathBuf, name: String) {
        self.run_in_background(
            move || sys::open_with_desktop(&path),
            move |app, is_open| {
                if !is_open {
                    app.show_note(&format!("No program could open {name}."));
                }
            },
        );
    }

    pub(super) fn swap_panels(&mut self) {
        let [left, right] = [self.panels[0].place.clone(), self.panels[1].place.clone()];
        self.panels[0].open_place(right);
        self.panels[1].open_place(left);
    }

    pub(super) fn show_same_folder(&mut self) {
        let place = self.active_panel().place.clone();
        self.other_panel().open_place(place);
    }

    pub(super) fn move_divider(&mut self, step: i16) {
        self.share = self.share.saturating_add_signed(step).clamp(20, 80);
    }

    pub(super) fn edit_address(&mut self) {
        let path = ask::path_text(&self.active_panel().place);
        let dialog = Dialog::new("Go to folder", "")
            .text("Folder", &path, "/")
            .close("Cancel", Look::Plain)
            .button("Go", Look::Main, |app, dialog| {
                let text = dialog.value(0).to_string();
                if let Err(reason) = app.open_written_folder(&text) {
                    app.show_form_again(dialog, &reason);
                }
            });
        self.show_dialog(dialog.start());
    }

    /// Opens a folder that was written by a person.
    pub(super) fn open_written_folder(&mut self, text: &str) -> Result<(), String> {
        let panel = self.active_panel();
        let path = archive::resolve_folder(text, &panel.place, &panel.home());
        if panel.place.is_local() && !path.is_dir() {
            return Err(format!("There is no folder {}.", path.display()));
        }
        panel.open_path(path);
        Ok(())
    }

    /// Places on this computer, the open connections and the favourites.
    pub(super) fn show_places(&mut self, panel: usize) {
        self.active = panel;
        let mut places = vec![("Home".to_string(), Place::local(home()))];
        places.extend(sys::list_disks().into_iter().map(|(name, path)| (name, Place::local(path))));
        for server in self.connections.iter().filter(|server| !server.is_lost()) {
            places.push((server.profile().name.clone(), Place::on(server, server.first_folder())));
        }
        let favourites = favourites::list(&self.options.favourites);
        let rows = places.iter().map(|(name, place)| {
            let path = ask::path_text(place);
            (name.clone(), if *name == path { String::new() } else { path })
        });
        let more = favourites.iter().map(|one| (one.name.clone(), one.describe()));
        let dialog = Dialog::new("Places", "").list(rows.chain(more).collect(), 0);
        let dialog = dialog.close("Cancel", Look::Plain).button("Open", Look::Main, {
            move |app, dialog| {
                let at = dialog.chosen(0);
                let next = match places.get(at) {
                    Some((_, place)) => Next::Open(place.clone()),
                    None => favourites[at - places.len()].open(),
                };
                match next {
                    Next::Again(reason) => app.show_form_again(dialog, &reason),
                    next => app.follow(next),
                }
            }
        });
        self.show_dialog(dialog.start());
    }
}
