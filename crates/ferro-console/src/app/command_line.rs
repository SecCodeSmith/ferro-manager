//! The command line below the panels.

use ferro_common::tools::complete;

use super::*;

impl App {
    pub(super) fn insert_selected_names(&mut self) {
        for path in self.active_panel().selected() {
            let name = shell::quote_word(&format::name(&path));
            self.line.key(KeyEvent::from(KeyCode::End));
            self.line.insert(&format!("{name} "));
        }
    }

    /// Completes the word before the cursor.
    pub(super) fn complete_line(&mut self) {
        // The note has the whole width of the screen, with a space on both sides.
        let columns = self.hits.iter().map(|(area, _)| area.right()).max().unwrap_or(80);
        let view = self.active_panel().view();
        let (text, cursor) = (self.line.text(), self.line.cursor());
        let done = complete::complete(text, cursor, &view, usize::from(columns).saturating_sub(2));
        self.line.replace(&done.line, done.at);
        if !done.note.is_empty() {
            self.show_note(&done.note);
        }
    }

    pub(super) fn recall_line(&mut self, back: bool) {
        self.recalled = match back {
            true => self.recalled.saturating_sub(1),
            false => (self.recalled + 1).min(self.earlier.len()),
        };
        self.line.set(self.earlier.get(self.recalled).map_or("", String::as_str));
    }

    pub(super) fn run_line(&mut self) {
        let line = self.line.text().trim().to_string();
        match shell::parse_line(&line) {
            Line::Nothing => {}
            Line::Home => {
                let home = self.active_panel().home();
                self.active_panel().open_path(home);
            }
            Line::Back => self.active_panel().go_back(),
            Line::Go(text) => {
                if let Err(reason) = self.open_written_folder(&text) {
                    return self.show_note(&reason);
                }
            }
            Line::Run(_) if !self.active_panel().place.is_local() => {
                return self.show_note(ask::ONLY_CD_ON_SERVER);
            }
            Line::Run(line) => {
                let folder = self.active_panel().place.path.clone();
                self.outside = Some(Outside::Run(line, folder));
            }
        }
        if !line.is_empty() {
            self.earlier.retain(|other| *other != line);
            self.earlier.push(line);
        }
        self.recalled = self.earlier.len();
        self.line.set("");
    }

    pub fn is_waiting_for_terminal(&self) -> bool {
        self.outside.is_some()
    }

    /// Work that the terminal has to do now.
    pub fn take_terminal_work(&mut self) -> Option<Outside> {
        self.outside.take()
    }

    /// A command ended. It may have changed files.
    pub fn handle_command_end(&mut self, problem: Option<String>) {
        if let Some(problem) = problem {
            self.show_note(&problem);
        }
        if let Some(copy) = self.opened.take().filter(WorkingCopy::has_changes) {
            self.save_on_server(copy, Saving::IfUnchanged);
        }
        self.panels.iter_mut().for_each(Panel::refresh);
    }
}
