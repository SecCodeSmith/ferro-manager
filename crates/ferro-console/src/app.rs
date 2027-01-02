//! The app without the terminal: what it knows, and what the keys do.

mod bindings;
mod command_line;
mod folders;
mod jobs;
mod keys;
mod menu;
mod mouse;
mod names;
mod options;
mod server_files;
mod servers;
mod sharing;
mod tools;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use ferro_bridge::Sharing;
use ferro_common::ask::{self, Look};
use ferro_common::bindings::Bindings;
use ferro_common::options::Options;
use ferro_common::server::Saving;
use ferro_common::shell::{self, Line};
use ferro_common::tools::archive;
use ferro_common::work::{About, Meter, RunningJob};
use ferro_common::{format, home, text};
use ferro_core::Engine;
use ferro_remote::{Connection, Keys, Place, SaveError, Settings, WorkingCopy};
use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Position, Rect};

use crate::dialog::{Dialog, moved};
use crate::input::Input;
use crate::panel::Panel;
use crate::sys;
pub use menu::OpenMenu;

type Call = Box<dyn FnOnce(&mut App) + Send>;

/// Something that needs the whole terminal for a while.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outside {
    /// A line for the shell, and its folder.
    Run(String, PathBuf),
    /// What the commands wrote.
    Look,
}

/// Something that the mouse can hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Menu(usize),
    Entry(usize),
    Panel(usize),
    Row(usize, usize),
    Key(KeyCode, KeyModifiers),
    /// A field or a button of the dialog, and a row in it.
    Dialog(usize, Option<usize>),
}

pub struct Running {
    pub job: Box<dyn RunningJob>,
    pub about: About,
    pub meter: Meter,
    started: Instant,
}

impl Running {
    /// A job that ends at once would only flicker.
    pub fn is_shown(&self) -> bool {
        self.started.elapsed() > Duration::from_millis(300)
    }
}

pub struct App {
    engine: Engine,
    pub panels: [Panel; 2],
    pub active: usize,
    /// The part of the first panel in percent.
    pub share: u16,
    pub options: Options,
    options_file: PathBuf,
    pub bindings: Bindings,
    settings: Settings,
    keys: Keys,
    connections: Vec<Arc<Connection>>,
    /// What other programs get from the servers.
    sharing: Option<Arc<Sharing>>,
    /// VS Code can use every server at once.
    shares_servers: bool,
    pub menu: Option<OpenMenu>,
    /// The first one is open.
    pub dialogs: VecDeque<Dialog>,
    last_dialog: u64,
    pub line: Input,
    /// Earlier lines. They may hold secrets, so they are never saved.
    earlier: Vec<String>,
    recalled: usize,
    pub jobs: Vec<Running>,
    note: Option<(String, Instant)>,
    outside: Option<Outside>,
    /// A file of a server that the program in the terminal has open.
    opened: Option<WorkingCopy>,
    /// Edited files that are on their way to a server.
    saving: usize,
    /// Edited files that wait for a new connection to their server.
    unsaved: Vec<WorkingCopy>,
    calls: (Sender<Call>, Receiver<Call>),
    system_is_dark: bool,
    /// Work of a function, and the window that shows it.
    work: Option<tools::Shown>,
    /// Until when closing waits for this work.
    work_limit: Instant,
    /// A folder to open when this server is connected.
    goal: Option<(String, PathBuf)>,
    /// Calls that have not come back yet.
    waiting: usize,
    watched: Instant,
    closing: bool,
    /// What is where on the screen. The last one is on top.
    pub hits: Vec<(Rect, Hit)>,
    clicked: Option<(Hit, Instant)>,
}

impl App {
    /// `config` is the folder of the settings, `ssh` the one of the keys.
    pub fn new(engine: Engine, config: &Path, ssh: PathBuf, folders: &[PathBuf]) -> Self {
        let options_file = config.join("settings.toml");
        let (options, damaged) = match Options::load(&options_file) {
            Ok(options) => (options, None),
            Err(reason) => (Options::default(), Some(reason)),
        };
        let mut app = Self {
            engine,
            panels: [0, 1].map(|index| Panel::new(options.start_folder(index, folders), &options)),
            active: 0,
            share: 50,
            options,
            settings: Settings::new(config),
            keys: Keys::new(ssh),
            connections: Vec::new(),
            sharing: None,
            shares_servers: false,
            menu: None,
            dialogs: VecDeque::new(),
            last_dialog: 0,
            line: Input::new(""),
            earlier: Vec::new(),
            recalled: 0,
            jobs: Vec::new(),
            note: None,
            outside: None,
            opened: None,
            saving: 0,
            unsaved: Vec::new(),
            calls: channel(),
            system_is_dark: false,
            work: None,
            work_limit: Instant::now(),
            goal: None,
            waiting: 0,
            watched: Instant::now(),
            closing: false,
            hits: Vec::new(),
            clicked: None,
            options_file,
            bindings: Bindings::default(),
        };
        app.load_bindings();
        if let Some(reason) = damaged {
            let file = format::folder(&app.options_file);
            app.show_note(&format!(
                "{file} cannot be read, so the default settings are used: {reason}"
            ));
        }
        app.recover_jobs();
        app
    }

    pub fn active_panel(&mut self) -> &mut Panel {
        &mut self.panels[self.active]
    }

    fn other_panel(&mut self) -> &mut Panel {
        &mut self.panels[1 - self.active]
    }

    // ----- Work on other threads -----

    /// Runs slow work on another thread and uses its result here.
    fn run_in_background<T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&mut App, T) + Send + 'static,
    ) {
        self.start_thread(Box::new(move || {
            let result = work();
            Box::new(move |app| then(app, result))
        }));
    }

    /// Exists only once in the program, whatever the work is.
    fn start_thread(&mut self, work: Box<dyn FnOnce() -> Call + Send>) {
        self.waiting += 1;
        let send = self.calls.0.clone();
        std::thread::spawn(move || {
            let then = work();
            // The app may be closed already.
            let _ = send.send(Box::new(move |app: &mut App| {
                app.waiting -= 1;
                then(app);
            }));
        });
    }

    /// Takes results, events of jobs and new folder contents.
    pub fn update(&mut self) {
        while let Ok(call) = self.calls.1.try_recv() {
            call(self);
        }
        self.handle_job_events();
        self.show_work_progress();
        for panel in &mut self.panels {
            panel.take_content(Duration::ZERO);
        }
        if self.watched.elapsed() > Duration::from_secs(1) {
            self.watched = Instant::now();
            self.panels.iter_mut().for_each(Panel::refresh_if_changed);
        }
    }

    /// Finds out whether the system is dark. The answer comes later.
    pub fn look_at_system_colours(&mut self) {
        self.run_in_background(ferro_common::read_system_dark, |app, dark| {
            app.system_is_dark = dark.unwrap_or(false);
        });
    }

    pub fn is_dark(&self) -> bool {
        self.options.colours.is_dark(self.system_is_dark)
    }

    /// How long the app can sleep if no key is pressed.
    pub fn poll_interval(&self) -> Duration {
        let busy =
            self.waiting > 0 || !self.jobs.is_empty() || self.panels.iter().any(Panel::is_reading);
        Duration::from_millis(if busy { 60 } else { 1000 })
    }

    pub fn is_done(&self) -> bool {
        let waits = self.work.is_some() && Instant::now() < self.work_limit;
        self.closing && self.jobs.is_empty() && self.saving == 0 && !waits
    }

    // ----- Messages -----

    fn show_note(&mut self, text: &str) {
        self.note = Some((text.into(), Instant::now()));
    }

    pub fn note(&self) -> Option<&str> {
        let (text, since) = self.note.as_ref()?;
        (since.elapsed() < Duration::from_secs(12)).then_some(text)
    }

    fn show_error(&mut self, title: &str, error: &dyn std::error::Error) {
        let text = format::sentence(&error.to_string());
        self.show_dialog(Dialog::new(title, &text).close("Close", Look::Main).start());
    }

    /// Shows a dialog now, above the others.
    fn show_dialog(&mut self, mut dialog: Dialog) -> u64 {
        self.last_dialog += 1;
        dialog.id = self.last_dialog;
        self.menu = None;
        self.dialogs.push_front(dialog);
        self.last_dialog
    }

    /// Shows a dialog after the others. A question that appears on its own must not get a key that
    /// was meant for another one.
    fn queue_dialog(&mut self, dialog: Dialog) {
        let menu = self.menu.take();
        self.show_dialog(dialog);
        self.menu = menu;
        self.dialogs.rotate_left(1);
    }

    /// Shows a form again, with the reason why it did not work.
    fn show_form_again(&mut self, mut dialog: Dialog, error: &str) {
        dialog.error = error.into();
        self.show_dialog(dialog.start());
    }

    /// Asks before a job, if the person wants that, and then runs it.
    fn confirm_then(
        &mut self,
        ask: bool,
        title: &str,
        word: &str,
        call: impl Fn(&mut App) + 'static,
    ) {
        if !ask {
            return call(self);
        }
        let dialog = Dialog::new(title, "").close("Cancel", Look::Plain);
        self.show_dialog(dialog.button(word, Look::Main, move |app, _| call(app)).start());
    }

    // ----- Keys -----

    pub fn handle_key(&mut self, key: KeyEvent) {
        if self.dialogs.is_empty() && self.menu.is_none() {
            if !self.handle_jump_key(key) {
                self.handle_panel_key(key);
            }
            return;
        }
        if self.menu.is_some() {
            return self.handle_menu_key(key);
        }
        if self.capture_key(key) {
            return;
        }
        let Some(dialog) = self.dialogs.front_mut() else { return };
        if let Some(button) = dialog.key(key) {
            self.press_button(button);
        }
    }

    /// Gives a key to a dialog that waits for one. Returns whether the dialog took it.
    fn capture_key(&mut self, key: KeyEvent) -> bool {
        let Some(chord) = bindings::read_chord(key) else { return false };
        let call = self.dialogs.front().and_then(|dialog| dialog.captured(&chord));
        if let Some(call) = call
            && let Some(dialog) = self.dialogs.pop_front()
        {
            call(self, dialog, chord);
            return true;
        }
        false
    }

    /// Closes the open dialog and does what the button says.
    fn press_button(&mut self, button: usize) {
        let call = self.dialogs.front().and_then(|dialog| dialog.call(button));
        if let Some(call) = call
            && let Some(dialog) = self.dialogs.pop_front()
        {
            call(self, dialog);
        }
    }

    pub fn paste(&mut self, text: &str) {
        self.end_jump();
        match self.dialogs.front_mut() {
            Some(dialog) => dialog.paste(text),
            None if self.menu.is_none() => self.line.insert(text),
            None => {}
        }
    }

    fn handle_panel_key(&mut self, key: KeyEvent) {
        const NONE: KeyModifiers = KeyModifiers::NONE;
        const SHIFT: KeyModifiers = KeyModifiers::SHIFT;
        const CONTROL: KeyModifiers = KeyModifiers::CONTROL;
        const ALT: KeyModifiers = KeyModifiers::ALT;
        let writing = !self.line.is_empty();
        let chord = bindings::read_chord(key).filter(|chord| !(writing && chord.edits_text()));
        if let Some(command) = chord.and_then(|chord| self.bindings.find_command(&chord)) {
            return self.run_command(command);
        }
        match (key.code, key.modifiers) {
            (KeyCode::F(9), NONE) => self.open_menu(),
            (KeyCode::Tab, NONE) if writing => self.complete_line(),
            (KeyCode::Tab, NONE | SHIFT) | (KeyCode::BackTab, _) => self.active = 1 - self.active,
            (KeyCode::Enter, ALT | CONTROL) => self.insert_selected_names(),
            (KeyCode::Enter, NONE) if writing => self.run_line(),
            (KeyCode::Enter, NONE) => self.open_entry(),
            (KeyCode::Esc, NONE) => self.line.set(""),
            (KeyCode::Insert, NONE) => self.pick_entry(),
            (KeyCode::Char(' '), NONE) if !writing => self.pick_entry(),
            (KeyCode::Char('+'), NONE | SHIFT) if !writing => self.run_command("mark-pattern"),
            (KeyCode::Char('-'), NONE) if !writing => self.run_command("unmark-pattern"),
            (KeyCode::Char('*'), NONE | SHIFT) if !writing => self.run_command("invert"),
            (KeyCode::Down, SHIFT) => self.active_panel().toggle_pick(1),
            (KeyCode::Up, SHIFT) => self.active_panel().toggle_pick(-1),
            (KeyCode::Char('a'), CONTROL) => self.active_panel().pick_all(),
            (KeyCode::Char('p'), ALT) => self.recall_line(true),
            (KeyCode::Char('n'), ALT) => self.recall_line(false),
            (KeyCode::Backspace, NONE) if !writing => self.go_up(),
            (KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown, NONE) => {
                self.move_cursor(key.code);
            }
            (KeyCode::Home | KeyCode::End, NONE) if !writing => self.move_cursor(key.code),
            _ => {
                self.line.key(key);
            }
        }
    }

    /// Selects an item or not, and goes on as the settings say.
    fn pick_entry(&mut self) {
        let step = isize::from(self.options.insert_moves_down);
        self.active_panel().toggle_pick(step);
    }

    fn move_cursor(&mut self, code: KeyCode) {
        let panel = self.active_panel();
        let page = panel.height.saturating_sub(1).max(1) as isize;
        let last = panel.rows().saturating_sub(1);
        panel.cursor = match code {
            KeyCode::PageUp => panel.cursor.saturating_add_signed(-page),
            KeyCode::PageDown => panel.cursor.saturating_add_signed(page).min(last),
            code => moved(code, panel.cursor, panel.rows()).unwrap_or(0),
        };
    }

    // ----- Closing -----

    fn request_exit(&mut self) {
        if !self.jobs.is_empty() {
            let dialog = Dialog::new("A job is still running", ask::STILL_RUNNING)
                .close("Keep open", Look::Main)
                .button("Cancel job and close", Look::Plain, |app, _| app.close());
            self.show_dialog(dialog.start());
            return;
        }
        let ask = self.options.confirm_exit;
        self.confirm_then(ask, "Close Ferro?", "Close", App::close);
    }

    /// Ends the app after the running jobs have cleaned up.
    pub fn close(&mut self) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.dialogs.clear();
        self.jobs.iter().for_each(|running| running.job.cancel());
        if let Some(shown) = &self.work {
            shown.watch.stop();
            // It can hang on a dead network.
            self.work_limit = Instant::now() + Duration::from_secs(3);
        }
        let places = self.panels.each_ref().map(|panel| panel.place.clone());
        self.options.save_folders(places, &self.options_file);
    }
}

#[cfg(test)]
mod tests;
