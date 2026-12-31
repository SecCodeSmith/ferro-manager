//! What the keys do in the window.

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
        if key == gdk::Key::F10 {
            self.window.close();
            return true;
        }
        let writing = GtkWindowExt::focus(&self.window).is_some_and(|w| w.is::<gtk::Text>());
        let used = gdk::ModifierType::CONTROL_MASK
            | gdk::ModifierType::SHIFT_MASK
            | gdk::ModifierType::ALT_MASK;
        let state = state & used;
        let (none, control) = (gdk::ModifierType::empty(), gdk::ModifierType::CONTROL_MASK);
        let (shift, alt) = (gdk::ModifierType::SHIFT_MASK, gdk::ModifierType::ALT_MASK);
        if state == control && matches!(key, gdk::Key::o | gdk::Key::Return | gdk::Key::KP_Enter) {
            if key == gdk::Key::o {
                self.toggle_output()
            } else {
                self.insert_selected_names()
            }
            return true;
        }
        if key == gdk::Key::c && state == control && self.command.is_running() {
            self.stop_command();
            return true;
        }
        if self.command.output_has_focus() {
            // Keys that change files must not work on a panel that is not in use.
            match key {
                gdk::Key::Escape => self.toggle_output(),
                gdk::Key::Tab => self.active_panel().focus(),
                _ => return self.type_into_command_line(key, state),
            }
            return true;
        }
        if key == gdk::Key::Escape && !writing && self.command.output.is_visible() {
            self.toggle_output();
            return true;
        }
        match key {
            gdk::Key::F5 | gdk::Key::F6 if self.command.has_focus() => return false,
            gdk::Key::F5 if state == none => self.request_transfer(false),
            gdk::Key::F6 if state == none => self.request_transfer(true),
            _ if writing => return false,
            gdk::Key::Tab if state == none => {
                self.activate_panel(1 - self.active.get());
                self.active_panel().focus();
            }
            gdk::Key::F8 | gdk::Key::Delete if state == none => self.request_trash(),
            gdk::Key::F8 | gdk::Key::Delete if state == shift => self.request_delete(),
            gdk::Key::BackSpace if state == none => self.active_panel().go_up(),
            gdk::Key::Insert if state == none => self.active_panel().toggle_selection(),
            gdk::Key::Up if state == alt => self.active_panel().go_up(),
            gdk::Key::Left if state == alt => self.active_panel().go_back(),
            gdk::Key::Right if state == alt => self.active_panel().go_forward(),
            gdk::Key::z if state == control => self.undo_last_job(),
            gdk::Key::h if state == control => self.toggle_hidden(),
            gdk::Key::r if state == control => self.panels.iter().for_each(|p| p.refresh()),
            gdk::Key::p if state == control => self.jobs.show_list(),
            gdk::Key::u if state == control => self.swap_panels(),
            gdk::Key::i if state == alt => self.show_same_folder(),
            gdk::Key::Left if state == alt | shift => self.move_divider(-1),
            gdk::Key::Right if state == alt | shift => self.move_divider(1),
            gdk::Key::F1 if state == none => self.show_all_keys(),
            gdk::Key::F1 | gdk::Key::F2 if state == alt => {
                self.activate_panel(usize::from(key == gdk::Key::F2));
                self.active_panel().open_places();
            }
            gdk::Key::j if state == control => self.show_history(),
            gdk::Key::l if state == control => self.active_panel().edit_address(),
            gdk::Key::q if state == control => self.window.close(),
            _ => return self.type_into_command_line(key, state),
        }
        true
    }

    /// A letter in a panel begins a command. Space keeps its meaning in the list.
    pub(super) fn type_into_command_line(&self, key: gdk::Key, state: gdk::ModifierType) -> bool {
        let letter = key.to_unicode().filter(|c| !c.is_control() && !c.is_whitespace());
        let plain = state.difference(gdk::ModifierType::SHIFT_MASK).is_empty();
        match letter {
            Some(letter) if plain => self.type_command(&letter.to_string()),
            _ => return false,
        }
        true
    }
}
