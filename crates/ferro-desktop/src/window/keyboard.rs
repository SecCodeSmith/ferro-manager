//! What the keys do in the window.

use ferro_common::bindings::Chord;

use super::bindings::read_chord;
use super::*;

impl App {
    pub(super) fn handle_key(self: &Rc<Self>, key: gdk::Key, state: gdk::ModifierType) -> bool {
        if self.sheets.is_open() {
            return false;
        }
        if key == gdk::Key::F9 {
            self.toggle_menu();
            return true;
        }
        if self.menus.is_open() || self.panels.iter().any(|panel| panel.places_open()) {
            return false;
        }
        let chord = read_chord(key, state);
        let writing = GtkWindowExt::focus(&self.window).is_some_and(|w| w.is::<gtk::Text>());
        let command = chord.as_ref().and_then(|key| self.bindings.borrow().find_command(key));
        if let (Some(chord), Some(command)) = (&chord, command)
            && self.can_run_now(command, chord, writing)
        {
            self.run_command(command);
            return true;
        }
        let name = chord.map(|chord| chord.to_string()).unwrap_or_default();
        if name == "Ctrl+Enter" {
            self.insert_selected_names();
            return true;
        }
        if self.command.output_has_focus() {
            match name.as_str() {
                "Escape" => self.toggle_output(),
                "Tab" => self.active_panel().focus(),
                _ => return self.type_into_command_line(key, state),
            }
            return true;
        }
        match name.as_str() {
            _ if writing => return false,
            "Escape" if self.command.output.is_visible() => self.toggle_output(),
            "Tab" | "Shift+Tab" => {
                self.activate_panel(1 - self.active.get());
                self.active_panel().focus();
            }
            "Backspace" => self.active_panel().go_up(),
            "+" => self.start_tool("mark-pattern"),
            "-" => self.start_tool("unmark-pattern"),
            "*" => self.start_tool("invert"),
            "Insert" | "Space" => self.active_panel().toggle_selection(),
            key if self.active_panel().move_past_marks(key) => {}
            _ => return self.type_into_command_line(key, state),
        }
        true
    }

    /// Whether a key may run its command, or belongs to the place that has the focus.
    fn can_run_now(&self, command: &str, key: &Chord, writing: bool) -> bool {
        match command {
            "stop" => self.command.is_running(),
            "output" => !(writing && key.edits_text()),
            "exit" if key.is_function_key() => true,
            // Keys that change files must not work on a panel that is not in use.
            _ if self.command.output_has_focus() => false,
            "copy" | "move" if writing => key.is_function_key() && !self.command.has_focus(),
            _ => !writing,
        }
    }

    /// A letter in a panel begins a command.
    pub(super) fn type_into_command_line(&self, key: gdk::Key, state: gdk::ModifierType) -> bool {
        let letter = key.to_unicode().filter(|c| !c.is_control() && !c.is_whitespace());
        let plain =
            !state.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK);
        match letter {
            Some(letter) if plain => self.type_command(&letter.to_string()),
            _ => return false,
        }
        true
    }
}
