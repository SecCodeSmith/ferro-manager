//! The row of menus. The names and letters are those of the desktop app.

use ferro_common::about::{self, Page};
use ferro_common::menu::{MENUS, OTHER_KEYS, letter};
use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::folders::NO_EDITOR;
use super::{App, Outside, archive, text};
use crate::dialog::{Dialog, moved};
use crate::panel::{Panel, Sort};
use ferro_common::ask::Look;

/// The menu that is open.
#[derive(Debug, Clone)]
pub struct OpenMenu {
    pub menu: usize,
    /// The chosen entry, without lines.
    pub row: usize,
    /// After F9 the first letter chooses the menu, even if the open one has an entry with it.
    pub choosing: bool,
}

/// One entry of an open menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// With `_` before the letter.
    pub name: String,
    pub key: String,
    /// Whether a mark shows that it is on.
    pub on: bool,
    pub usable: bool,
    /// Whether a line separates it from the entry above.
    pub line: bool,
    pub command: String,
}

/// Terminals have no such key, or use it for something else.
const OTHER_THAN_DESKTOP: [(&str, &str); 2] =
    [("Ctrl+Enter", "Alt+Enter"), ("Up, Down", "Alt+P, Alt+N")];

impl App {
    pub(super) fn open_menu(&mut self) {
        let mine = MENUS.iter().position(|menu| menu.3 == Some(self.active));
        self.menu = Some(OpenMenu { menu: mine.unwrap_or(0), row: 0, choosing: true });
    }

    /// The entries of a menu as they are now.
    pub fn menu_rows(&self, menu: usize) -> Vec<Row> {
        let (_, _, sections, panel) = MENUS[menu];
        let mut rows = Vec::new();
        for (index, entries) in sections.iter().enumerate() {
            for (position, (name, command)) in entries.iter().enumerate() {
                // A command has the terminal for itself, so Ctrl+C reaches it directly.
                if *command == "stop" {
                    continue;
                }
                let shown = panel.map(|panel| &self.panels[panel]);
                let on = match (*command, shown) {
                    ("sort::Name", Some(panel)) => panel.sort == Sort::Name,
                    ("sort::Size", Some(panel)) => panel.sort == Sort::Size,
                    ("sort::Modified", Some(panel)) => panel.sort == Sort::Modified,
                    ("reverse", Some(panel)) => panel.reverse,
                    ("hidden", _) => self.options.hidden_files,
                    _ => false,
                };
                let usable =
                    *command != "disconnect" || shown.is_some_and(|panel| !panel.place.is_local());
                // Both panels have the same commands, and a key works for the active one.
                let key = self.bindings.first_key(command).filter(|_| panel.is_none());
                let key = key.map(ToString::to_string).unwrap_or_default();
                rows.push(Row {
                    name: name.to_string(),
                    key,
                    on,
                    usable,
                    line: position == 0 && index > 0,
                    command: command.to_string(),
                });
            }
            if panel.is_some() && index == 0 {
                // The windows for connections report a file that cannot be read.
                let profiles = self.settings.load().unwrap_or_default();
                for (number, profile) in (1..).zip(profiles.into_iter().take(9)) {
                    rows.push(Row {
                        name: format!("_{number}  {}", profile.name),
                        key: String::new(),
                        on: false,
                        usable: true,
                        line: number == 1,
                        command: format!("saved::{}", profile.name),
                    });
                }
            }
        }
        rows
    }

    pub(super) fn handle_menu_key(&mut self, key: KeyEvent) {
        let Some(open) = self.menu.clone() else { return };
        let rows = self.menu_rows(open.menu);
        let count = MENUS.len();
        let to = |menu| Some(OpenMenu { menu, row: 0, choosing: false });
        match key.code {
            KeyCode::Esc | KeyCode::F(9) => self.menu = None,
            KeyCode::Left => self.menu = to((open.menu + count - 1) % count),
            KeyCode::Right | KeyCode::Tab => self.menu = to((open.menu + 1) % count),
            KeyCode::Enter => self.choose_entry(open.row),
            KeyCode::Up if open.row == 0 => self.move_in_menu(rows.len() - 1),
            KeyCode::Down if open.row + 1 == rows.len() => self.move_in_menu(0),
            KeyCode::Char(c) => {
                let c = c.to_ascii_lowercase();
                let menu =
                    MENUS.iter().position(|menu| menu.0.to_ascii_lowercase() == c.to_string());
                let row = rows.iter().position(|row| letter(&row.name) == Some(c));
                match (menu, row) {
                    (Some(menu), _) if open.choosing => self.menu = to(menu),
                    (_, Some(row)) => self.choose_entry(row),
                    _ => {}
                }
            }
            code => {
                if let Some(row) = moved(code, open.row, rows.len()) {
                    self.move_in_menu(row);
                }
            }
        }
    }

    fn move_in_menu(&mut self, row: usize) {
        if let Some(menu) = &mut self.menu {
            menu.row = row;
            menu.choosing = false;
        }
    }

    /// Does what an entry of the open menu says.
    pub(super) fn choose_entry(&mut self, row: usize) {
        let Some(open) = &self.menu else { return };
        let (rows, panel) = (self.menu_rows(open.menu), MENUS[open.menu].3);
        let Some(row) = rows.get(row).filter(|row| row.usable) else { return };
        self.menu = None;
        // The entries of a panel make it the active one first.
        self.active = panel.unwrap_or(self.active);
        self.run_command(&row.command);
    }

    pub(super) fn run_command(&mut self, command: &str) {
        let other = &self.panels[1 - self.active].place;
        if archive::refuses(command, &self.panels[self.active].place, other) {
            return self.show_note(archive::ONLY_READ);
        }
        let (sort, reverse) = (self.active_panel().sort, self.active_panel().reverse);
        match command {
            "link" => self.show_address_form(""),
            "disconnect" => self.disconnect_shown(),
            "sort::Name" => self.active_panel().sort_by(Sort::Name, reverse),
            "sort::Size" => self.active_panel().sort_by(Sort::Size, reverse),
            "sort::Modified" => self.active_panel().sort_by(Sort::Modified, reverse),
            "reverse" => self.active_panel().sort_by(sort, !reverse),
            "places" => self.show_places(self.active),
            "go-to" => self.edit_address(),
            "refresh" => self.active_panel().refresh(),
            "copy" => self.request_transfer(false),
            "move" => self.request_transfer(true),
            "rename" => self.request_rename(),
            "new-folder" => self.request_new_folder(),
            "view" => self.view_file(),
            "edit" => self.show_file(text::find_editor(), NO_EDITOR),
            "trash" => self.request_trash(),
            "delete" => self.request_delete(),
            "undo" => self.undo_last_job(),
            "history" => self.show_history(),
            "jobs" => self.show_jobs(),
            "exit" => self.request_exit(),
            "hidden" => self.toggle_hidden(),
            "swap" => self.swap_panels(),
            "same-folder" => self.show_same_folder(),
            "larger" => self.move_divider(5),
            "smaller" => self.move_divider(-5),
            "command-line" => self.show_note("Just type: every letter goes to the command line."),
            "output" => self.outside = Some(Outside::Look),
            "open-connection" => self.show_connections(false),
            "new-connection" => self.edit_connection(None, false),
            "connection-settings" => self.show_connections(true),
            "ssh-keys" => self.show_keys(None),
            "sharing" => self.show_sharing(),
            "open-vscode" => self.open_in_vscode(false),
            "map-drive" => self.map_drive(),
            "unmap-drives" => self.unmap_drives(),
            "copying" => self.show_copying(),
            "layout" => self.show_layout(),
            "file-list" => self.show_file_list(),
            "confirmation" => self.show_confirmation(),
            "colours" => self.show_colours(),
            "keys" => self.show_all_keys(),
            "change-keys" => self.show_bindings(""),
            "up" => self.go_up(),
            "back" => self.active_panel().go_back(),
            "forward" => self.active_panel().go_forward(),
            "refresh-both" => self.panels.iter_mut().for_each(Panel::refresh),
            "places-left" => self.show_places(0),
            "places-right" => self.show_places(1),
            // Here the command itself gets Ctrl+C, so there is nothing to stop.
            "stop" => {}
            "jump" => self.start_jump(),
            "about" => self.show_about(Page::Notes),
            other => match other.strip_prefix("saved::") {
                Some(name) => {
                    self.goal = None;
                    self.open_saved(name);
                }
                None => self.start_tool(other),
            },
        }
    }

    pub(super) fn show_all_keys(&mut self) {
        let other = OTHER_KEYS.iter().map(|(key, name)| {
            let changed = OTHER_THAN_DESKTOP.iter().find(|(desktop, _)| desktop == key);
            (changed.map_or(*key, |(_, here)| here).to_string(), name.to_string())
        });
        let changeable = self.bindings.all().iter();
        let changeable = changeable.filter(|b| b.can_change() && !b.keys.is_empty());
        let entries = changeable.map(|b| (b.describe_keys(), b.name.clone()));
        let rows: Vec<_> = other.chain(entries).collect();
        let text = "If the terminal keeps a key for itself, use the menus with F9.";
        let dialog = Dialog::new("Keys", text).table(rows);
        // The arrow keys scroll at once, and Enter still closes.
        let dialog = dialog.close("Close", Look::Main);
        let about = |app: &mut App, _| app.show_about(Page::Notes);
        let dialog = dialog.button("About Ferro", Look::Plain, about);
        let change = |app: &mut App, _| app.show_bindings("");
        self.show_dialog(dialog.button("Change keys", Look::Plain, change).start());
    }

    /// Version, and the release notes or the licence.
    pub(super) fn show_about(&mut self, page: Page) {
        let dialog = Dialog::new(&about::title(), &about::summary()).page(&page.text());
        let dialog = dialog.close("Close", Look::Main);
        let other = move |app: &mut App, _| app.show_about(page.other());
        self.show_dialog(dialog.button(page.other().name(), Look::Plain, other).start());
    }
}
