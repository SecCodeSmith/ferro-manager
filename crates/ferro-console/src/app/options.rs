//! The windows for settings.

use ferro_common::ask::{Look, MOVE_TO_TRASH, SHARE_SERVERS, SHARING_TEXT};
use ferro_common::options::{Colours, Conflict, Options};

use super::App;
use crate::dialog::Dialog;

type Field = fn(&mut Options) -> &mut bool;

impl App {
    /// Changes settings, uses them at once and saves them.
    pub(super) fn change_options(&mut self, change: impl FnOnce(&mut Options)) {
        let shared = self.options.share_servers;
        self.options.read_favourites(&self.options_file);
        change(&mut self.options);
        if shared && !self.options.share_servers {
            self.end_sharing();
        }
        for panel in &mut self.panels {
            panel.use_options(&self.options);
        }
        if let Err(reason) = self.options.save(&self.options_file) {
            self.show_note(&format!("The settings work now, but were not saved: {reason}"));
        }
    }

    pub(super) fn toggle_hidden(&mut self) {
        self.change_options(|options| options.hidden_files = !options.hidden_files);
    }

    /// Adds a check box for each setting, and the buttons.
    fn show_options(&mut self, mut dialog: Dialog, fields: &'static [(&'static str, Field)]) {
        let first = dialog.fields.len();
        for (name, field) in fields {
            dialog = dialog.check(name, *field(&mut self.options));
        }
        let dialog = dialog.close("Cancel", Look::Plain);
        let dialog = dialog.button("Save", Look::Main, move |app, dialog| {
            app.change_options(|options| {
                if first > 0 {
                    options.conflict = match dialog.chosen(0) {
                        1 => Conflict::Skip,
                        2 => Conflict::KeepBoth,
                        _ => Conflict::Ask,
                    };
                }
                for (index, (_, field)) in fields.iter().enumerate() {
                    *field(options) = dialog.is_on(first + index);
                }
            });
        });
        self.show_dialog(dialog.start());
    }

    pub(super) fn show_copying(&mut self) {
        let values = ["Ask", "Skip the new item", "Keep both"].map(String::from).to_vec();
        let now = match self.options.conflict {
            Conflict::Ask => 0,
            Conflict::Skip => 1,
            Conflict::KeepBoth => 2,
        };
        let dialog = Dialog::new("Copying and start", "");
        self.show_options(
            dialog.choice("If a name is in use", values, now),
            &[
                ("Compare every copy with its source (slower)", |o| &mut o.compare_copies),
                ("Open the last folders at the next start", |o| &mut o.remember_folders),
            ],
        );
    }

    pub(super) fn show_file_list(&mut self) {
        self.show_options(
            Dialog::new("File list", ""),
            &[
                ("Show hidden files", |o| &mut o.hidden_files),
                ("Folders before files", |o| &mut o.folders_first),
                ("Show the time of the last change", |o| &mut o.show_time),
                ("Space and Insert move down", |o| &mut o.insert_moves_down),
            ],
        );
    }

    pub(super) fn show_confirmation(&mut self) {
        let text = "Ferro always asks before it deletes permanently. It should also ask before:";
        self.show_options(
            Dialog::new("Confirmation", text),
            &[
                ("Copy", |o| &mut o.confirm_copy),
                ("Move", |o| &mut o.confirm_move),
                (MOVE_TO_TRASH, |o| &mut o.confirm_trash),
                ("Close Ferro", |o| &mut o.confirm_exit),
            ],
        );
    }

    pub(super) fn show_layout(&mut self) {
        self.show_options(
            Dialog::new("Layout", ""),
            &[
                ("One panel above the other", |o| &mut o.stacked),
                ("Show the keys at the bottom", |o| &mut o.key_bar),
            ],
        );
    }

    pub(super) fn show_sharing(&mut self) {
        self.show_options(
            Dialog::new("Sharing", SHARING_TEXT),
            &[(SHARE_SERVERS, |o| &mut o.share_servers)],
        );
    }

    pub(super) fn show_colours(&mut self) {
        let names = Colours::NAMES.map(String::from).to_vec();
        let dialog = Dialog::new("Colours", "")
            .choice("Colours", names, self.options.colours.index())
            .close("Cancel", Look::Plain)
            .button("Save", Look::Main, |app, dialog| {
                let colours = Colours::from_index(dialog.chosen(0));
                app.change_options(|options| options.colours = colours);
            });
        self.show_dialog(dialog.start());
    }
}
