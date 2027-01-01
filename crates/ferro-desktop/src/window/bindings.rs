//! The window for changing keys, and keys as GTK has them.

use std::rc::Rc;

use ferro_common::bindings::{Binding, Bindings, Chord, KeyChange};
use gtk::prelude::*;
use gtk::{gdk, glib};

use super::connections::{choose, row, scrolling};
use super::{App, weak_call};
use crate::sheet::{Look, Sheet, paragraph};

const TEXT: &str = "Choose a command, then Change. F9 always opens the menus.";

/// Keys that GTK and Ferro call differently.
const GTK_NAMES: [(&str, &str); 12] = [
    ("PageUp", "Page_Up"),
    ("PageDown", "Page_Down"),
    ("Enter", "Return"),
    ("Backspace", "BackSpace"),
    ("Space", "space"),
    ("Tab", "ISO_Left_Tab"),
    ("+", "plus"),
    ("-", "minus"),
    (".", "period"),
    (",", "comma"),
    ("/", "slash"),
    ("=", "equal"),
];

/// The key as the settings know it. A key with Super or similar is none of Ferro's.
pub(super) fn read_chord(key: gdk::Key, state: gdk::ModifierType) -> Option<Chord> {
    use gdk::ModifierType as Held;
    if state.intersects(Held::SUPER_MASK | Held::HYPER_MASK | Held::META_MASK) {
        return None;
    }
    let sign = key.to_unicode().filter(|c| !c.is_control()).map(String::from);
    let name = sign.or_else(|| {
        let name = key.name()?;
        let name = name.strip_prefix("KP_").unwrap_or(&name);
        let other = GTK_NAMES.iter().find(|(_, gtk)| *gtk == name);
        Some(other.map_or(name, |(own, _)| own).to_string())
    })?;
    let holds = |modifier| state.contains(modifier);
    Chord::new(&name, holds(Held::CONTROL_MASK), holds(Held::ALT_MASK), holds(Held::SHIFT_MASK))
}

/// The text that makes GTK show a key in a menu.
pub(super) fn format_accelerator(chord: &Chord) -> Option<glib::GString> {
    let other = GTK_NAMES.iter().find(|(own, _)| *own == chord.key());
    let key = gdk::Key::from_name(other.map_or(chord.key(), |(_, gtk)| gtk))?;
    let mut state = gdk::ModifierType::empty();
    state.set(gdk::ModifierType::CONTROL_MASK, chord.has_control());
    state.set(gdk::ModifierType::ALT_MASK, chord.has_alt());
    state.set(gdk::ModifierType::SHIFT_MASK, chord.has_shift());
    Some(gtk::accelerator_name(key, state))
}

impl App {
    /// Uses the keys of the settings, and says which ones are not possible.
    pub(super) fn load_bindings(self: &Rc<Self>) {
        let (bindings, problems) = Bindings::new(&self.options.borrow().keys);
        self.menus.fill(&bindings);
        self.bindings.replace(bindings);
        self.fill_key_bar();
        if !problems.is_empty() {
            self.show_note(&format!("Some keys in the settings: {}", problems.join(" ")), None);
        }
    }

    /// Lists the commands with their keys, with this one selected.
    pub(super) fn show_bindings(self: &Rc<Self>, chosen: &str, error: &str) {
        let all = self.bindings.borrow().all().to_vec();
        let all: Rc<Vec<Binding>> =
            Rc::new(all.into_iter().filter(|binding| binding.can_change()).collect());
        let mut sheet = Sheet::new("Change keys", TEXT);
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).build();
        for binding in all.iter() {
            let keys = binding.describe_keys();
            list.append(&row(&binding.name, if keys.is_empty() { "no key" } else { &keys }, ""));
        }
        sheet.add(&scrolling(&list));
        add_error(&sheet, error);
        let selected = {
            let (list, all) = (list.clone(), Rc::clone(&all));
            move || all.get(list.selected_row()?.index() as usize).cloned()
        };
        sheet.button(&self.sheets, "Close", Look::Plain, || {});
        for (name, change) in [("Default", KeyChange::Reset), ("No key", KeyChange::Remove)] {
            let selected = selected.clone();
            let call = weak_call(self, move |app| {
                if let Some(binding) = selected() {
                    let result = app.change_binding(&binding, change.clone());
                    app.show_bindings(binding.command, &result.err().unwrap_or_default());
                }
            });
            sheet.button(&self.sheets, name, Look::Plain, call);
        }
        let change = weak_call(self, move |app| {
            if let Some(binding) = selected() {
                app.ask_for_key(binding, "");
            }
        });
        sheet.button(&self.sheets, "Change", Look::Main, change);
        let index = all.iter().position(|binding| binding.command == chosen);
        choose(&mut sheet, &list, index.unwrap_or(0));
        self.sheets.show(sheet);
    }

    /// Waits for the new key of a command.
    fn ask_for_key(self: &Rc<Self>, binding: Binding, error: &str) {
        let text = "Press the new key. If nothing happens, the desktop keeps that key for itself.";
        let mut sheet = Sheet::new(&format!("New key for “{}”", binding.name), text);
        add_error(&sheet, error);
        let command = binding.command;
        let back = weak_call(self, move |app| app.show_bindings(command, ""));
        sheet.button(&self.sheets, "Cancel", Look::Plain, back);

        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (app, root) = (Rc::downgrade(self), sheet.root());
        let root = root.downgrade();
        keys.connect_key_pressed(move |_, key, _, state| {
            let chord = read_chord(key, state).filter(|chord| !chord.moves_in_window());
            let (Some(app), Some(root), Some(chord)) = (app.upgrade(), root.upgrade(), chord)
            else {
                return glib::Propagation::Proceed;
            };
            app.sheets.dismiss(&root);
            match app.change_binding(&binding, KeyChange::Use(chord)) {
                Ok(()) => app.show_bindings(command, ""),
                Err(reason) => app.ask_for_key(binding.clone(), &reason),
            }
            glib::Propagation::Stop
        });
        sheet.root().add_controller(keys);
        self.sheets.show(sheet);
    }

    /// Changes and saves the keys of a command.
    fn change_binding(self: &Rc<Self>, binding: &Binding, change: KeyChange) -> Result<(), String> {
        let mut keys = self.options.borrow().keys.clone();
        self.bindings.borrow().change(&mut keys, binding.command, change)?;
        self.change_options(|options| options.keys = keys);
        self.load_bindings();
        Ok(())
    }
}

fn add_error(sheet: &Sheet, error: &str) {
    if !error.is_empty() {
        let label = paragraph(error);
        label.add_css_class("error");
        sheet.add(&label);
    }
}
