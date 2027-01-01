//! The window for changing keys.

use ferro_common::ask::Look;
use ferro_common::bindings::{Binding, Bindings, Chord, KeyChange};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::App;
use crate::dialog::Dialog;

const TEXT: &str = "Choose a command, then Change. F9 always opens the menus.";

/// The key as the settings know it. A key with Super or similar is none of Ferro's.
pub(super) fn read_chord(key: KeyEvent) -> Option<Chord> {
    let known = KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT;
    if !known.contains(key.modifiers) {
        return None;
    }
    let name = match key.code {
        KeyCode::Char(c) => c.to_string(),
        KeyCode::F(number) => format!("F{number}"),
        KeyCode::Esc => "Escape".into(),
        KeyCode::Delete => "Delete".into(),
        KeyCode::Insert => "Insert".into(),
        KeyCode::Enter => "Enter".into(),
        KeyCode::Tab => "Tab".into(),
        KeyCode::Backspace => "Backspace".into(),
        KeyCode::Left => "Left".into(),
        KeyCode::Right => "Right".into(),
        KeyCode::Up => "Up".into(),
        KeyCode::Down => "Down".into(),
        KeyCode::Home => "Home".into(),
        KeyCode::End => "End".into(),
        KeyCode::PageUp => "PageUp".into(),
        KeyCode::PageDown => "PageDown".into(),
        _ => return None,
    };
    let holds = |modifier| key.modifiers.contains(modifier);
    let [control, alt] = [KeyModifiers::CONTROL, KeyModifiers::ALT].map(holds);
    Chord::new(&name, control, alt, holds(KeyModifiers::SHIFT))
}

impl App {
    /// Uses the keys of the settings, and says which ones are not possible.
    pub(super) fn load_bindings(&mut self) {
        let (bindings, problems) = Bindings::new(&self.options.keys);
        self.bindings = bindings;
        if !problems.is_empty() {
            self.show_note(&format!("Some keys in the settings: {}", problems.join(" ")));
        }
    }

    /// Lists the commands with their keys, with this one selected.
    pub(super) fn show_bindings(&mut self, chosen: &str) {
        let all: Vec<Binding> =
            self.bindings.all().iter().filter(|binding| binding.can_change()).cloned().collect();
        let row = |binding: &Binding| {
            let keys = binding.describe_keys();
            (binding.name.clone(), if keys.is_empty() { "no key".into() } else { keys })
        };
        let at = all.iter().position(|binding| binding.command == chosen).unwrap_or(0);
        let mut dialog = Dialog::new("Change keys", TEXT)
            .list(all.iter().map(row).collect(), at)
            .close("Close", Look::Plain);
        for (name, change) in [("Default", KeyChange::Reset), ("No key", KeyChange::Remove)] {
            let commands: Vec<_> = all.iter().map(|binding| binding.command).collect();
            dialog = dialog.button(name, Look::Plain, move |app, dialog| {
                let command = commands[dialog.chosen(0)];
                if let Err(reason) = app.change_binding(command, change.clone()) {
                    app.show_form_again(dialog, &reason);
                }
            });
        }
        let dialog = dialog.button("Change", Look::Main, move |app, dialog| {
            app.ask_for_key(all[dialog.chosen(0)].clone());
        });
        self.show_dialog(dialog.start());
    }

    /// Waits for the new key of a command.
    fn ask_for_key(&mut self, binding: Binding) {
        let text = "Press the new key. If nothing happens, the terminal keeps that key for itself.";
        let command = binding.command;
        let dialog = Dialog::new(&format!("New key for “{}”", binding.name), text)
            .button("Cancel", Look::Plain, move |app, _| app.show_bindings(command))
            .capture(move |app, dialog, key| {
                if let Err(reason) = app.change_binding(command, KeyChange::Use(key)) {
                    app.show_form_again(dialog, &reason);
                }
            });
        self.show_dialog(dialog.start());
    }

    /// Changes and saves the keys of a command, and shows the list again.
    fn change_binding(&mut self, command: &str, change: KeyChange) -> Result<(), String> {
        let mut keys = self.options.keys.clone();
        self.bindings.change(&mut keys, command, change)?;
        self.change_options(|options| options.keys = keys);
        self.load_bindings();
        self.show_bindings(command);
        Ok(())
    }
}
