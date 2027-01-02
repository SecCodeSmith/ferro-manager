//! The main window.

mod bindings;
mod closing;
mod command;
mod connections;
mod jobs;
mod keyboard;
mod keys;
mod menu;
mod names;
mod options;
mod server_files;
mod sharing;
mod title;
mod tools;
mod view;

use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ferro_bridge::{Sharing, media};
use ferro_common::arguments::Opening;
use ferro_common::ask::{MOVE_TO_TRASH, TRASH};
use ferro_common::bindings::Bindings;
use ferro_common::text;
use ferro_common::tools::{Watch, archive};
use ferro_common::work::{About, ServerJob, find_target};
use ferro_core::{
    Config, Engine, Error, Interrupted, Job, JobKind, Options as JobOptions, Outcome, Plan, Report,
    Request,
};
use ferro_remote::{Connection, Keys, Place, Removal, Settings};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};

use crate::jobs::{Jobs, build_fact_list};
use crate::note::Note;
use crate::options::Options;
use crate::panel::Panel;
use crate::sheet::{Look, Sheet, Sheets, paragraph};
use crate::{ask, colours, format, slow, system};

type Command = fn(&Rc<App>);

struct App {
    window: gtk::ApplicationWindow,
    engine: Engine,
    panels: [Rc<Panel>; 2],
    active: Cell<usize>,
    options: RefCell<Options>,
    options_file: PathBuf,
    system_is_dark: Cell<bool>,
    /// Tells about new colours of the system as long as it is kept.
    follower: OnceCell<colours::Follower>,
    split: gtk::Paned,
    key_bar: gtk::Box,
    sheets: Rc<Sheets>,
    jobs: Rc<Jobs>,
    note: Rc<Note>,
    closing: Cell<bool>,
    /// Work of the functions of both apps that still runs, with a hint in its window.
    work: RefCell<Vec<(Arc<Watch>, gtk::Label)>>,
    menus: menu::Menus,
    command: command::CommandLine,
    connections: RefCell<Vec<Arc<Connection>>>,
    /// What other programs get from the servers.
    sharing: Arc<Sharing>,
    /// VS Code can use every server at once.
    shares_servers: Cell<bool>,
    settings: Settings,
    keys: Keys,
    /// Files of servers that an editor has open.
    edited: RefCell<Vec<server_files::Edited>>,
    /// Edited files that are on their way to a server.
    saving: Cell<usize>,
    /// A timer looks at the edited files.
    watching: Cell<bool>,
    /// The person knows that edited files are not on their server.
    leaves_files: Cell<bool>,
    /// The window closes when every edited file is on its server.
    closes_after_saving: Cell<bool>,
    /// Nothing is saved while the person decides whether to save.
    holds_saving: Cell<bool>,
    /// A question about an edited file is open.
    undecided: Cell<bool>,
    bindings: RefCell<Bindings>,
    /// A folder to open when this server is connected.
    goal: RefCell<Option<(String, PathBuf)>>,
    /// Tells about new disks only as long as it is kept.
    disks: RefCell<Option<gio::VolumeMonitor>>,
}

/// Runs a call that reads a disk or the journal on another thread.
async fn run_in_background<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    let result = slow::run(work).await;
    result.unwrap_or_else(|| Err(Error::Journal("an internal error occurred".into())))
}

fn show_start_error(app: &gtk::Application, error: &Error) {
    let text = format!("Ferro cannot start: {error}");
    let label = gtk::Label::builder().label(&text).wrap(true).css_classes(["message"]);
    let window = gtk::ApplicationWindow::builder().application(app).title("Ferro");
    window.child(&label.build()).default_width(480).default_height(200).build().present();
}

pub fn open(app: &gtk::Application, opening: &Opening) {
    let started =
        Config::from_env().and_then(|config| Ok((config.state_dir.clone(), Engine::open(config)?)));
    let (state, engine) = match started {
        Ok(started) => started,
        Err(e) => {
            // Without the journal nothing can be undone or recovered, so no job may run.
            return show_start_error(app, &e);
        }
    };
    archive::remove_leftovers(&state);
    let unpacked = state.clone();
    app.connect_shutdown(move |_| archive::close(&unpacked));
    let home = ferro_common::home();
    let options_file = ferro_common::config_folder().join("settings.toml");
    let (options, damaged) = match Options::load(&options_file) {
        Ok(options) => (options, None),
        Err(reason) => (Options::default(), Some(reason)),
    };
    let panels =
        [0, 1].map(|index| Panel::new(options.start_folder(index, &opening.folders), &options));

    let split = gtk::Paned::builder()
        .start_child(&panels[0].root)
        .end_child(&panels[1].root)
        .shrink_start_child(false)
        .shrink_end_child(false)
        .position(588)
        .vexpand(true)
        .build();
    let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let sheets = Sheets::new(&page);
    let jobs = Jobs::new(Rc::clone(&sheets));

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Ferro")
        .default_width(1200)
        .default_height(760)
        .child(&sheets.overlay)
        .css_classes(["ferro"])
        .build();

    let this = Rc::new(App {
        window: window.clone(),
        engine,
        panels,
        active: Cell::new(0),
        options: RefCell::new(options),
        options_file,
        system_is_dark: Cell::new(false),
        follower: OnceCell::new(),
        split,
        key_bar: gtk::Box::new(gtk::Orientation::Horizontal, 3),
        sheets,
        jobs,
        note: Note::new(),
        closing: Cell::new(false),
        work: RefCell::default(),
        menus: menu::Menus::new(),
        command: command::CommandLine::new(),
        connections: RefCell::default(),
        sharing: Sharing::new(&state),
        shares_servers: Cell::new(opening.shares),
        settings: Settings::new(&ferro_common::config_folder()),
        keys: Keys::new(home.join(".ssh")),
        edited: RefCell::default(),
        saving: Cell::new(0),
        watching: Cell::new(false),
        leaves_files: Cell::new(false),
        closes_after_saving: Cell::new(false),
        holds_saving: Cell::new(false),
        undecided: Cell::new(false),
        bindings: RefCell::default(),
        goal: RefCell::default(),
        disks: RefCell::default(),
    });
    window.set_titlebar(Some(&this.build_header()));
    page.append(&this.menus.row);
    page.append(&this.split);
    page.append(&this.command.output);
    page.append(&this.jobs.list);
    page.append(&this.note.root);
    page.append(&this.command.row);
    page.append(&this.key_bar);
    this.connect_signals();
    this.follow_system_colours();
    this.apply_options();
    window.present();
    this.activate_panel(0);
    this.panels[0].focus();
    this.load_bindings();
    this.recover_jobs();
    if let Some(reason) = damaged {
        let file = format::folder(&this.options_file);
        let text = format!("{file} cannot be read, so the default settings are used: {reason}");
        this.show_note(&text, None);
    }
    if let Some(server) = &opening.server {
        this.open_server(server);
    }
}

/// Calls a method of the app from a signal without keeping the app alive.
fn weak_call(app: &Rc<App>, call: impl Fn(&Rc<App>) + 'static) -> impl Fn() + 'static {
    let weak: Weak<App> = Rc::downgrade(app);
    move || {
        if let Some(app) = weak.upgrade() {
            call(&app);
        }
    }
}

impl App {
    fn build_header(self: &Rc<Self>) -> gtk::HeaderBar {
        let bar = gtk::HeaderBar::new();
        title::add_window_buttons(&bar, &self.window);
        let button = |icon: &str, tip: &'static str, command: &'static str| {
            let button = gtk::Button::builder().icon_name(icon).tooltip_text(tip).build();
            button.set_focusable(false);
            let call = weak_call(self, move |app| app.run_command(command));
            button.connect_clicked(move |_| call());
            // The key can change, so it is looked up each time.
            let weak = Rc::downgrade(self);
            button.connect_query_tooltip(move |_, _, _, _, tooltip| {
                let key = weak.upgrade().and_then(|app| app.first_key(command));
                tooltip.set_text(Some(&key.map_or(tip.into(), |key| format!("{tip} ({key})"))));
                true
            });
            button
        };
        bar.pack_start(&button("go-previous-symbolic", "Back", "back"));
        bar.pack_start(&button("go-next-symbolic", "Forward", "forward"));
        bar.pack_start(&button("go-up-symbolic", "Up", "up"));
        let dark = button("", "Dark or light", "dark");
        dark.set_child(Some(&title::Sign::Moon.build()));
        bar.pack_end(&dark);
        bar.pack_end(&button("view-reveal-symbolic", "Hidden files", "hidden"));
        bar.pack_end(&button("document-open-recent-symbolic", "History", "history"));
        bar
    }

    /// The first key of a command as a text.
    fn first_key(&self, command: &str) -> Option<String> {
        self.bindings.borrow().first_key(command).map(ToString::to_string)
    }

    /// Fills the row of buttons at the bottom with the keys as they are now.
    fn fill_key_bar(self: &Rc<Self>) {
        let bar = &self.key_bar;
        bar.add_css_class("commands");
        bar.set_homogeneous(true);
        while let Some(button) = bar.first_child() {
            bar.remove(&button);
        }
        let commands = [
            ("keys", "Help"),
            ("rename", "Rename"),
            ("view", "View"),
            ("edit", "Edit"),
            ("copy", "Copy"),
            ("move", "Move"),
            ("new-folder", "Folder"),
            ("trash", "Trash"),
            ("menus", "Menus"),
            ("exit", "Exit"),
        ];
        for (command, name) in commands {
            let text = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            text.set_halign(gtk::Align::Center);
            let key = if command == "menus" { Some("F9".into()) } else { self.first_key(command) };
            if let Some(key) = key {
                text.append(&gtk::Label::builder().label(key).css_classes(["key"]).build());
            }
            text.append(&gtk::Label::new(Some(name)));
            let button = gtk::Button::builder().child(&text).focusable(false).build();
            let call = weak_call(self, move |app| app.run_command(command));
            button.connect_clicked(move |_| call());
            bar.append(&button);
        }
    }

    /// Shows new disks at once.
    fn connect_disks(self: &Rc<Self>) {
        let disks = gio::VolumeMonitor::get();
        let changed =
            weak_call(self, |app| app.panels.iter().for_each(|panel| panel.show_drives()));
        let changed = Rc::new(changed);
        let call = Rc::clone(&changed);
        disks.connect_mount_added(move |_, _| call());
        disks.connect_mount_removed(move |_, _| changed());
        self.disks.replace(Some(disks));
    }

    fn connect_signals(self: &Rc<Self>) {
        for index in 0..2 {
            let call = weak_call(self, move |app| app.activate_panel(index));
            self.panels[index].connect_focus(call);
            let weak = Rc::downgrade(self);
            self.panels[index].connect_note(move |text| {
                if let Some(app) = weak.upgrade() {
                    app.show_note(text, None);
                }
            });
        }
        for (index, panel) in self.panels.iter().enumerate() {
            let weak = Rc::downgrade(self);
            panel.connect_favourite(move |favourite| {
                if let Some(app) = weak.upgrade() {
                    app.activate_panel(index);
                    app.follow(favourite.open());
                }
            });
        }
        let focus = weak_call(self, |app| app.active_panel().focus());
        self.sheets.connect_empty(focus);

        let weak = Rc::downgrade(self);
        self.jobs.connect_end(move |about, report, id| {
            if let Some(app) = weak.upgrade() {
                app.handle_job_end(about, report, id);
            }
        });
        self.connect_menu();
        self.connect_disks();
        self.connect_command_line();
        let weak = Rc::downgrade(self);
        self.note.connect_undo(move |job| {
            if let Some(app) = weak.upgrade() {
                app.undo_job(job);
            }
        });

        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, state| {
            let done = weak.upgrade().is_some_and(|app| app.handle_key(key, state));
            if done { glib::Propagation::Stop } else { glib::Propagation::Proceed }
        });
        self.window.add_controller(keys);

        // The window keeps the app alive until it is closed.
        let app = Rc::clone(self);
        self.window.connect_close_request(move |_| app.handle_close());
    }

    fn active_panel(&self) -> &Rc<Panel> {
        &self.panels[self.active.get()]
    }

    fn other_panel(&self) -> &Rc<Panel> {
        &self.panels[1 - self.active.get()]
    }

    fn activate_panel(&self, index: usize) {
        self.active.set(index);
        self.panels[index].set_active(true);
        self.panels[1 - index].set_active(false);
        self.update_prompt();
    }

    fn toggle_hidden(self: &Rc<Self>) {
        self.change_options(|options| options.hidden_files = !options.hidden_files);
    }

    fn show_note(&self, text: &str, undo: Option<i64>) {
        self.note.show(text, undo);
    }

    fn show_error(self: &Rc<Self>, title: &str, error: &dyn std::error::Error) {
        let mut sheet = Sheet::new(title, &format::sentence(&error.to_string()));
        sheet.button(&self.sheets, "Close", Look::Main, || {});
        self.sheets.show(sheet);
    }
}
