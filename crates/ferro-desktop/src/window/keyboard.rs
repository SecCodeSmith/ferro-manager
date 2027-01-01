//! What the keys do in the window.

use ferro_common::bindings::Chord;
use ferro_common::tools::jump::Step;

use super::bindings::read_chord;
use super::*;

impl App {
    pub(super) fn handle_key(self: &Rc<Self>, key: gdk::Key, state: gdk::ModifierType) -> bool {
        if self.sheets.is_open() {
            return false;
        }
        let menu_open = self.menus.is_open() || self.panels.iter().any(|p| p.places_open());
        if !menu_open && self.handle_jump_key(key, state) {
            return true;
        }
        if key == gdk::Key::F9 {
            self.toggle_menu();
            return true;
        }
        if menu_open {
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

    /// Gives a key to the jump. Returns whether it has done all its work.
    fn handle_jump_key(&self, key: gdk::Key, state: gdk::ModifierType) -> bool {
        let panel = self.active_panel();
        // A key that Ferro does not know, such as Shift alone, changes nothing.
        let Some(chord) = read_chord(key, state).filter(|_| panel.is_jumping()) else {
            return false;
        };
        if !panel.has_row_focus() {
            panel.end_jump();
            return false;
        }
        let is_jump = self.bindings.borrow().find_command(&chord) == Some("jump");
        let name = chord.to_string();
        let step = match (name.as_str(), read_letter(key, state)) {
            _ if is_jump => Some(Step::Next),
            ("Down", _) => Some(Step::Next),
            ("Up", _) => Some(Step::Previous),
            ("Backspace", _) => Some(Step::Shorten),
            (_, letter) => letter.map(Step::Add),
        };
        match step {
            Some(step) => panel.follow_jump(step),
            // Enter opens the row with the focus.
            None => panel.end_jump(),
        }
        step.is_some() || name == "Escape"
    }

    /// A letter in a panel begins a command.
    pub(super) fn type_into_command_line(&self, key: gdk::Key, state: gdk::ModifierType) -> bool {
        let letter = read_letter(key, state).filter(|c| !c.is_whitespace());
        if let Some(letter) = letter {
            self.type_command(&letter.to_string());
        }
        letter.is_some()
    }
}

/// The letter or sign that a key writes.
fn read_letter(key: gdk::Key, state: gdk::ModifierType) -> Option<char> {
    let held = gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK;
    key.to_unicode().filter(|c| !c.is_control() && !state.intersects(held))
}
