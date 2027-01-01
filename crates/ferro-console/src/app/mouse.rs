//! What the mouse does. Everything works without it too.

use super::*;

impl App {
    pub fn handle_mouse(&mut self, mouse: MouseEvent) {
        let at = Position::new(mouse.column, mouse.row);
        let hit = self.hits.iter().rev().find(|(area, _)| area.contains(at)).map(|(_, hit)| *hit);
        let wheel = match mouse.kind {
            MouseEventKind::ScrollUp => KeyCode::Up,
            MouseEventKind::ScrollDown => KeyCode::Down,
            MouseEventKind::Down(MouseButton::Left) => return self.handle_click(hit),
            _ => return,
        };
        if self.dialogs.is_empty()
            && self.menu.is_none()
            && let Some(Hit::Panel(panel) | Hit::Row(panel, _)) = hit
        {
            self.end_jump();
            self.active = panel;
            (0..3).for_each(|_| self.move_cursor(wheel));
        }
    }

    pub(super) fn handle_click(&mut self, hit: Option<Hit>) {
        self.end_jump();
        let before = self.clicked.take();
        let twice = before.is_some_and(|(old, time)| {
            Some(old) == hit && time.elapsed() < Duration::from_millis(400)
        });
        if self.menu.is_none() && !self.dialogs.is_empty() {
            if let Some(Hit::Dialog(index, row)) = hit {
                self.click_dialog(index, row, twice);
            }
        } else {
            let was_open = self.menu.take();
            match hit {
                Some(Hit::Menu(menu)) if was_open.as_ref().is_none_or(|m| m.menu != menu) => {
                    self.menu = Some(OpenMenu { menu, row: 0, choosing: false });
                }
                Some(Hit::Entry(row)) => {
                    self.menu = was_open;
                    self.choose_entry(row);
                }
                // A click beside an open menu only closes it.
                _ if was_open.is_some() => {}
                Some(Hit::Key(code, modifiers)) => self.handle_key(KeyEvent::new(code, modifiers)),
                Some(Hit::Panel(panel)) => self.active = panel,
                Some(Hit::Row(panel, row)) => {
                    self.active = panel;
                    self.active_panel().cursor = row;
                    if twice {
                        self.open_entry();
                    }
                }
                _ => {}
            }
        }
        // A third click begins again.
        self.clicked = hit.filter(|_| !twice).map(|hit| (hit, Instant::now()));
    }

    pub(super) fn click_dialog(&mut self, index: usize, row: Option<usize>, twice: bool) {
        let Some(dialog) = self.dialogs.front_mut() else { return };
        dialog.focus = index;
        if let Some(button) = dialog.focused_button() {
            return self.press_button(button);
        }
        if let Some(row) = row {
            let steps = row as isize - dialog.chosen(index) as isize;
            let code = if steps < 0 { KeyCode::Up } else { KeyCode::Down };
            for _ in 0..steps.unsigned_abs() {
                dialog.key(KeyEvent::from(code));
            }
            if twice && let Some(button) = dialog.key(KeyEvent::from(KeyCode::Enter)) {
                self.press_button(button);
            }
        } else {
            dialog.key(KeyEvent::from(KeyCode::Char(' ')));
        }
    }
}
