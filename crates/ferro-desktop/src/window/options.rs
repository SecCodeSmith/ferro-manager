//! The windows for settings.

use std::rc::Rc;

use ferro_common::ask::MOVE_TO_TRASH;
use gtk::prelude::*;
use gtk::{gdk, glib};

use super::connections::Form;
use super::{App, weak_call};
use crate::options::{Colours, Conflict, Options};
use crate::sheet::{Look, Sheet};
use crate::{ask, colours};

type Field = fn(&mut Options) -> &mut bool;

impl App {
    /// Changes settings, uses them at once and saves them.
    pub(super) fn change_options(self: &Rc<Self>, change: impl FnOnce(&mut Options)) {
        let shared = self.options.borrow().share_servers;
        self.options.borrow_mut().read_favourites(&self.options_file);
        change(&mut self.options.borrow_mut());
        if shared && !self.options.borrow().share_servers {
            self.end_sharing();
        }
        self.apply_options();
        let result = self.options.borrow().save(&self.options_file);
        if let Err(reason) = result {
            self.show_note(&format!("The settings work now, but were not saved: {reason}"), None);
        }
    }

    pub(super) fn apply_options(&self) {
        let options = self.options.borrow();
        for panel in &self.panels {
            panel.apply_options(&options);
        }
        self.key_bar.set_visible(options.key_bar);
        let direction = match options.stacked {
            true => gtk::Orientation::Vertical,
            false => gtk::Orientation::Horizontal,
        };
        if self.split.orientation() != direction {
            self.split.set_orientation(direction);
            let split = self.split.clone();
            // The halves are known only after GTK has arranged the panels anew.
            glib::timeout_add_local_once(std::time::Duration::from_millis(60), move || {
                let stacked = split.orientation() == gtk::Orientation::Vertical;
                let length = if stacked { split.height() } else { split.width() };
                split.set_position(length / 2);
            });
        }
        drop(options);
        self.apply_colours();
    }

    fn apply_colours(&self) {
        let dark = self.options.borrow().colours.is_dark(self.system_is_dark.get());
        if let Some(settings) = gtk::Settings::default()
            && settings.is_gtk_application_prefer_dark_theme() != dark
        {
            settings.set_gtk_application_prefer_dark_theme(dark);
        }
    }

    pub(super) fn follow_system_colours(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let follower = colours::follow_system(&self.window, move |dark| {
            if let Some(app) = weak.upgrade() {
                app.system_is_dark.set(dark);
                app.apply_colours();
            }
        });
        let _ = self.follower.set(follower);
    }

    /// A window with check boxes. `more` adds other fields and returns how to read them.
    fn show_options(
        self: &Rc<Self>,
        title: &str,
        text: &str,
        fields: &[(&str, Field)],
        more: impl FnOnce(&mut Sheet, &Options) -> Box<dyn Fn(&mut Options)>,
    ) {
        let mut now = self.options.borrow().clone();
        let mut sheet = Sheet::new(title, text);
        let read = more(&mut sheet, &now);
        let checks = gtk::Box::new(gtk::Orientation::Vertical, 6);
        checks.add_css_class("checks");
        let mut boxes = Vec::new();
        for (name, field) in fields {
            let check = gtk::CheckButton::with_label(name);
            check.set_active(*field(&mut now));
            checks.append(&check);
            boxes.push((check, *field));
        }
        // Enter would change the check box. Here it saves, like in the other windows.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let inside = checks.clone();
        keys.connect_key_pressed(move |_, key, _, _| match key {
            gdk::Key::Return | gdk::Key::KP_Enter => {
                inside.activate_default();
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        });
        checks.add_controller(keys);
        sheet.add(&checks);
        let first = boxes.first().map(|(check, _)| check.clone());
        sheet.button(&self.sheets, "Cancel", Look::Plain, || {});
        let save = weak_call(self, move |app| {
            app.change_options(|options| {
                read(options);
                for (check, field) in &boxes {
                    *field(options) = check.is_active();
                }
            });
        });
        sheet.button(&self.sheets, "Save", Look::Main, save);
        if let Some(first) = first {
            sheet.focus_on(&first);
        }
        self.sheets.show(sheet);
    }

    pub(super) fn show_copying(self: &Rc<Self>) {
        let fields: [(&str, Field); 2] = [
            ("Compare every copy with its source (slower)", |o| &mut o.compare_copies),
            ("Open the last folders at the next start", |o| &mut o.remember_folders),
        ];
        self.show_options("Copying and start", "", &fields, |sheet, now| {
            let form = Form::new();
            let ways = gtk::DropDown::from_strings(&["Ask", "Skip the new item", "Keep both"]);
            ways.set_selected(match now.conflict {
                Conflict::Ask => 0,
                Conflict::Skip => 1,
                Conflict::KeepBoth => 2,
            });
            form.add("If a name is in use", &ways);
            sheet.add(&form.grid);
            Box::new(move |options| {
                options.conflict = match ways.selected() {
                    1 => Conflict::Skip,
                    2 => Conflict::KeepBoth,
                    _ => Conflict::Ask,
                };
            })
        });
    }

    pub(super) fn show_file_list(self: &Rc<Self>) {
        let fields: [(&str, Field); 4] = [
            ("Show hidden files", |o| &mut o.hidden_files),
            ("Folders before files", |o| &mut o.folders_first),
            ("Show the time of the last change", |o| &mut o.show_time),
            ("Space and Insert move down", |o| &mut o.insert_moves_down),
        ];
        self.show_options("File list", "", &fields, |_, _| Box::new(|_| {}));
    }

    pub(super) fn show_confirmation(self: &Rc<Self>) {
        let fields: [(&str, Field); 4] = [
            ("Copy", |o| &mut o.confirm_copy),
            ("Move", |o| &mut o.confirm_move),
            (MOVE_TO_TRASH, |o| &mut o.confirm_trash),
            ("Close Ferro", |o| &mut o.confirm_exit),
        ];
        let text = "Ferro always asks before it deletes permanently. It should also ask before:";
        self.show_options("Confirmation", text, &fields, |_, _| Box::new(|_| {}));
    }

    pub(super) fn show_layout(self: &Rc<Self>) {
        let fields: [(&str, Field); 2] = [
            ("One panel above the other", |o| &mut o.stacked),
            ("Show the keys at the bottom", |o| &mut o.key_bar),
        ];
        self.show_options("Layout", "", &fields, |_, _| Box::new(|_| {}));
    }

    pub(super) fn show_sharing(self: &Rc<Self>) {
        let fields: [(&str, Field); 1] = [(ask::SHARE_SERVERS, |o| &mut o.share_servers)];
        self.show_options("Sharing", ask::SHARING_TEXT, &fields, |_, _| Box::new(|_| {}));
    }

    pub(super) fn show_colours(self: &Rc<Self>) {
        self.show_options("Colours", "", &[], |sheet, now| {
            let form = Form::new();
            let ways = gtk::DropDown::from_strings(&Colours::NAMES);
            ways.set_selected(now.colours.index() as u32);
            form.add("Colours", &ways);
            sheet.add(&form.grid);
            sheet.focus_on(&ways);
            Box::new(move |options| {
                options.colours = Colours::from_index(ways.selected() as usize);
            })
        });
    }

    /// Asks before a job, if the person wants that, and then runs it.
    pub(super) fn confirm_then(
        self: &Rc<Self>,
        ask: bool,
        title: &str,
        word: &str,
        call: impl Fn(&Rc<App>) + 'static,
    ) {
        if !ask {
            return call(self);
        }
        let mut sheet = Sheet::new(title, "");
        sheet.button(&self.sheets, "Cancel", Look::Plain, || {});
        sheet.button(&self.sheets, word, Look::Main, weak_call(self, call));
        self.sheets.show(sheet);
    }
}
