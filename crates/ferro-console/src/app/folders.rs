//! Opening files and folders, and moving the panels.

use super::*;

pub(super) const NO_VIEWER: &str = "No viewer was found. Install less, or set PAGER.";
pub(super) const NO_EDITOR: &str = "No editor was found. Install one, or set EDITOR.";

impl App {
    pub(super) fn open_entry(&mut self) {
        let panel = self.active_panel();
        let Some(entry) = panel.entry(panel.cursor) else {
            return if panel.rows() > 0 {
                panel.go_up()
            };
        };
        let path = panel.place.path.join(&entry.name);
        if entry.folder {
            panel.open_path(path);
        } else if !panel.place.is_local() {
            self.show_note(ask::VIEW_OR_EDIT);
        } else if ["WAYLAND_DISPLAY", "DISPLAY"].iter().any(|v| std::env::var_os(v).is_some()) {
            self.open_with_desktop(&path);
        } else {
            self.show_file(text::find_viewer(), NO_VIEWER);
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
        self.outside = Some(Outside::Run(line, place.path));
    }

    pub(super) fn open_with_desktop(&mut self, path: &Path) {
        use std::process::{Command, Stdio};
        let mut command = Command::new("xdg-open");
        command.arg(path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let name = format::name(path);
        self.run_in_background(
            move || command.status(),
            move |app, status| {
                if !status.is_ok_and(|status| status.success()) {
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
        let path = self.active_panel().place.path.to_string_lossy().into_owned();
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
        let path = shell::resolve_folder(text, &panel.place.path, &panel.home());
        if panel.place.is_local() && !path.is_dir() {
            return Err(format!("There is no folder {}.", path.display()));
        }
        panel.open_path(path);
        Ok(())
    }

    /// Places on this computer, and the open connections.
    pub(super) fn show_places(&mut self, panel: usize) {
        self.active = panel;
        let mut places = vec![
            ("Home".to_string(), Place::local(home())),
            ("File system".into(), Place::local("/")),
        ];
        for path in
            parse_mounts(&std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default())
        {
            places.push((format::name(&path), Place::local(path)));
        }
        for server in self.connections.iter().filter(|server| !server.is_lost()) {
            places.push((server.profile().name.clone(), Place::on(server, server.first_folder())));
        }
        let rows = places.iter().map(|(name, place)| {
            let path = place.path.display().to_string();
            (name.clone(), if *name == path { String::new() } else { path })
        });
        let dialog = Dialog::new("Places", "").list(rows.collect(), 0);
        let dialog = dialog.close("Cancel", Look::Plain).button("Open", Look::Main, {
            move |app, dialog| app.active_panel().open_place(places[dialog.chosen(0)].1.clone())
        });
        self.show_dialog(dialog.start());
    }
}

/// Disks that were mounted for people, from the list of the kernel.
pub(super) fn parse_mounts(text: &str) -> Vec<PathBuf> {
    let path = |line: &str| {
        // Spaces in names are written as numbers.
        let path = line.split(' ').nth(4)?;
        let path = path.replace("\\040", " ").replace("\\011", "\t").replace("\\134", "\\");
        let shown = ["/media/", "/run/media/", "/mnt"].iter().any(|start| path.starts_with(start));
        shown.then(|| PathBuf::from(path))
    };
    text.lines().filter_map(path).collect()
}
