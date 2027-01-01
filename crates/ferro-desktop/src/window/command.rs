//! The command line below the panels, and the output of commands.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::TryRecvError;
use std::time::Duration;

use ferro_common::tools::complete;
use gtk::prelude::*;
use gtk::{gdk, glib};

use super::{App, weak_call};
use crate::shell::{self, Line, News, Running};
use crate::{ask, format};

/// Older output is dropped, so that an endless command cannot fill the memory.
const LONGEST: i32 = 1_000_000;

pub(super) struct CommandLine {
    pub row: gtk::Box,
    pub output: gtk::ScrolledWindow,
    prompt: gtk::Label,
    entry: gtk::Entry,
    text: gtk::TextView,
    running: RefCell<Option<Running>>,
    /// Ctrl+C was pressed once. The second time forces the end.
    stopping: Cell<bool>,
    /// Bytes of a letter that has not arrived completely.
    rest: RefCell<Vec<u8>>,
    /// Earlier lines. They may hold secrets, so they are never saved.
    earlier: RefCell<Vec<String>>,
    place: Cell<usize>,
}

impl CommandLine {
    pub fn new() -> Self {
        let prompt = gtk::Label::builder().css_classes(["prompt"]).max_width_chars(40);
        let prompt = prompt.ellipsize(gtk::pango::EllipsizeMode::Start).build();
        let hint = "cd folder, or any command";
        let entry = gtk::Entry::builder().hexpand(true).placeholder_text(hint).build();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.add_css_class("command-line");
        row.append(&prompt);
        row.append(&entry);
        let text = gtk::TextView::builder().editable(false).cursor_visible(false).monospace(true);
        let text = text.wrap_mode(gtk::WrapMode::WordChar).build();
        let output = gtk::ScrolledWindow::builder().child(&text).height_request(190);
        let output = output.css_classes(["output"]).visible(false).build();
        Self {
            row,
            output,
            prompt,
            entry,
            text,
            running: RefCell::default(),
            stopping: Cell::new(false),
            rest: RefCell::default(),
            earlier: RefCell::default(),
            place: Cell::new(0),
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.borrow().is_some()
    }

    pub fn has_focus(&self) -> bool {
        self.entry.focus_child().is_some() || self.entry.has_focus()
    }

    pub fn output_has_focus(&self) -> bool {
        self.text.has_focus()
    }

    /// Ends the command for good, before the window closes.
    pub fn kill(&self) {
        if let Some(running) = &*self.running.borrow() {
            running.stop(true);
        }
    }

    fn write(&self, text: &str) {
        let buffer = self.text.buffer();
        // Zero bytes cannot be shown.
        buffer.insert(&mut buffer.end_iter(), &text.replace('\0', "\u{fffd}"));
        let extra = buffer.char_count() - LONGEST;
        if extra > 0 {
            buffer.delete(&mut buffer.start_iter(), &mut buffer.iter_at_offset(extra));
        }
        let mark = buffer.create_mark(None, &buffer.end_iter(), false);
        self.text.scroll_mark_onscreen(&mark);
        buffer.delete_mark(&mark);
    }

    fn write_bytes(&self, bytes: &[u8], end: bool) {
        let mut rest = self.rest.borrow_mut();
        rest.extend(bytes);
        let mut ready = rest.len();
        if let Err(e) = std::str::from_utf8(&rest)
            && e.error_len().is_none()
            && !end
        {
            ready = e.valid_up_to();
        }
        let text: Vec<u8> = rest.drain(..ready).collect();
        if !text.is_empty() {
            self.write(&String::from_utf8_lossy(&text));
        }
    }

    fn recall_line(&self, back: bool) {
        let earlier = self.earlier.borrow();
        let place = match back {
            true => self.place.get().saturating_sub(1),
            false => (self.place.get() + 1).min(earlier.len()),
        };
        self.place.set(place);
        self.entry.set_text(earlier.get(place).map_or("", String::as_str));
        self.entry.set_position(-1);
    }
}

impl App {
    pub(super) fn connect_command_line(self: &Rc<Self>) {
        let run = weak_call(self, App::run_line);
        self.command.entry.connect_activate(move |_| run());
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(app) = weak.upgrade() else { return glib::Propagation::Proceed };
            match key {
                gdk::Key::Up => app.command.recall_line(true),
                gdk::Key::Down => app.command.recall_line(false),
                gdk::Key::Escape => {
                    app.command.entry.set_text("");
                    app.active_panel().focus();
                }
                gdk::Key::Tab if app.command.entry.text().is_empty() => app.active_panel().focus(),
                gdk::Key::Tab => app.complete_line(),
                // The text stays for later.
                gdk::Key::ISO_Left_Tab => {
                    app.activate_panel(1 - app.active.get());
                    app.active_panel().focus();
                }
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        self.command.entry.add_controller(keys);
        for panel in &self.panels {
            let changed = weak_call(self, |app| app.update_prompt());
            panel.connect_place(changed);
        }
    }

    pub(super) fn update_prompt(&self) {
        let place = self.active_panel().place();
        let folder = match place.server {
            Some(server) => format!("{}: {}", server.profile().name, place.path.display()),
            None => format::folder(&place.path),
        };
        self.command.prompt.set_text(&format!("{folder} $"));
    }

    /// Writes into the command line, like typing in a panel does.
    pub(super) fn type_command(&self, text: &str) {
        let entry = &self.command.entry;
        entry.grab_focus_without_selecting();
        let mut position = entry.text().chars().count() as i32;
        entry.insert_text(text, &mut position);
        entry.set_position(position);
    }

    /// Completes the word before the cursor.
    fn complete_line(&self) {
        let (entry, view) = (&self.command.entry, self.active_panel().view());
        let text = entry.text();
        // GTK counts letters, and not bytes.
        let cursor = text.chars().take(entry.position() as usize).map(char::len_utf8).sum();
        // A letter is about 8 pixels wide. The note itself cuts what is too long.
        let columns = (self.window.width() / 8) as usize;
        let done = complete::complete(&text, cursor, &view, columns);
        entry.set_text(&done.line);
        entry.set_position(done.line[..done.at].chars().count() as i32);
        if !done.note.is_empty() {
            self.show_note(&done.note, None);
        }
    }

    /// Adds the names of the selected items, with quotes where the shell needs them.
    pub(super) fn insert_selected_names(&self) {
        for path in self.active_panel().selected() {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let name = shell::quote_word(&name);
            self.type_command(&format!("{name} "));
        }
    }

    pub(super) fn toggle_output(self: &Rc<Self>) {
        let show = !self.command.output.is_visible();
        self.command.output.set_visible(show);
        if show {
            self.command.text.grab_focus();
        } else {
            self.active_panel().focus();
        }
    }

    pub(super) fn stop_command(self: &Rc<Self>) {
        if let Some(running) = &*self.command.running.borrow() {
            running.stop(self.command.stopping.replace(true));
        }
    }

    fn run_line(self: &Rc<Self>) {
        let line = self.command.entry.text().trim().to_string();
        let (panel, place) = (self.active_panel(), self.active_panel().place());
        match shell::parse_line(&line) {
            Line::Nothing => {}
            Line::Home => panel.go_home(),
            Line::Back => panel.go_back(),
            Line::Go(text) => {
                let path = shell::resolve_folder(&text, &place.path, &panel.home());
                if place.is_local() && !path.is_dir() {
                    return self
                        .show_note(&format!("There is no folder {}.", path.display()), None);
                }
                panel.open_path(path);
            }
            Line::Run(_) if !place.is_local() => {
                return self.show_note(ask::ONLY_CD_ON_SERVER, None);
            }
            Line::Run(_) if self.command.is_running() => {
                let text = "Another command is still running. Ctrl+C stops it.";
                return self.show_note(text, None);
            }
            Line::Run(line) => match Running::start(&line, &place.path) {
                Ok(running) => self.follow_command(line, running),
                Err(e) => return self.show_note(&format!("The command did not start: {e}"), None),
            },
        }
        if !line.is_empty() {
            let mut earlier = self.command.earlier.borrow_mut();
            earlier.retain(|other| *other != line);
            earlier.push(line);
            self.command.place.set(earlier.len());
        }
        self.command.entry.set_text("");
        self.active_panel().focus();
    }

    /// Shows the output of a command until it ends.
    fn follow_command(self: &Rc<Self>, line: String, running: Running) {
        let command = &self.command;
        command.stopping.set(false);
        command.rest.borrow_mut().clear();
        command.write(&format!("$ {line}\n"));
        *command.running.borrow_mut() = Some(running);
        let weak = Rc::downgrade(self);
        let mut turns = 0;
        glib::timeout_add_local(Duration::from_millis(30), move || {
            let Some(app) = weak.upgrade() else { return glib::ControlFlow::Break };
            turns += 1;
            if turns == 16 {
                // After half a second it should be visible that something is running.
                app.command.output.set_visible(true);
            }
            // A limit for each turn keeps the window usable.
            for _ in 0..16 {
                let news = app.command.running.borrow().as_ref().map(|r| r.news.try_recv());
                match news {
                    Some(Ok(News::Output(bytes))) => {
                        app.command.output.set_visible(true);
                        app.command.write_bytes(&bytes, false);
                    }
                    Some(Err(TryRecvError::Empty)) => return glib::ControlFlow::Continue,
                    Some(Ok(News::End(status))) => {
                        app.command.write_bytes(&[], true);
                        app.command.running.borrow_mut().take();
                        let problem = shell::problem(status);
                        if let Some(problem) = &problem {
                            app.command.write(&format!("[{problem}]\n"));
                        }
                        let result = problem.unwrap_or_else(|| "is done".into());
                        app.show_note(&format!("{line} {result}."), None);
                        app.panels.iter().for_each(|panel| panel.refresh());
                        return glib::ControlFlow::Break;
                    }
                    Some(Err(TryRecvError::Disconnected)) | None => {
                        app.command.running.borrow_mut().take();
                        return glib::ControlFlow::Break;
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    }
}
