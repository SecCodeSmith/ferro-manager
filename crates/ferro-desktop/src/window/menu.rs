//! The row of menus at the top. F9 opens it, and then every entry has a letter.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, gio, glib, pango};

use ferro_common::about::{self, Page};
use ferro_common::bindings::Bindings;
use ferro_common::menu::{MENUS, OTHER_KEYS};
use ferro_common::tools::archive;

use super::bindings::format_accelerator;
use super::{App, Command, weak_call};
use crate::sheet::{Look, Sheet};

/// The name of the action for a command. Commands for a panel exist once for each panel.
fn action_name(command: &str, panel: Option<usize>) -> String {
    match (panel, command.split_once("::")) {
        (Some(panel), Some((name, value))) => format!("{name}-{panel}::{value}"),
        (Some(panel), None) => format!("{command}-{panel}"),
        (None, _) => command.to_string(),
    }
}

pub(super) struct Menus {
    pub row: gtk::Box,
    buttons: Vec<gtk::MenuButton>,
    models: Vec<gio::Menu>,
    /// The entries for the saved connections, left and right.
    saved: [gio::Menu; 2],
    names: RefCell<Vec<String>>,
    /// After F9 the first letter chooses the menu, even if the open one has an entry with it.
    choosing: Cell<bool>,
}

impl Menus {
    pub fn new() -> Self {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        row.add_css_class("menu-row");
        let saved = [gio::Menu::new(), gio::Menu::new()];
        let mut buttons = Vec::new();
        let mut models = Vec::new();
        for (letter, rest, _, _) in MENUS {
            let menu = gio::Menu::new();
            let text = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            text.append(&gtk::Label::builder().label(letter).css_classes(["letter"]).build());
            text.append(&gtk::Label::new(Some(rest)));
            let button = gtk::MenuButton::builder().child(&text).menu_model(&menu);
            let button = button.css_classes(["menu-button"]).focusable(false).build();
            // The real button is inside. Like the others at the top, it never takes the focus.
            if let Some(inside) = button.first_child() {
                inside.set_focusable(false);
            }
            if let Some(popover) = button.popover() {
                popover.set_has_arrow(false);
                popover.set_halign(gtk::Align::Start);
            }
            row.append(&button);
            buttons.push(button);
            models.push(menu);
        }
        let hint = gtk::Label::builder().label("F9").css_classes(["key"]).hexpand(true);
        row.append(&hint.halign(gtk::Align::End).build());
        Self { row, buttons, models, saved, names: RefCell::default(), choosing: Cell::new(false) }
    }

    /// Writes the entries with the keys as they are now.
    pub fn fill(&self, bindings: &Bindings) {
        for (menu, (_, _, sections, panel)) in self.models.iter().zip(MENUS) {
            menu.remove_all();
            for (index, entries) in sections.iter().enumerate() {
                let section = gio::Menu::new();
                for (label, command) in *entries {
                    let action = format!("win.{}", action_name(command, panel));
                    let item = gio::MenuItem::new(Some(label), Some(&action));
                    // Both panels have the same commands, and a key works for the active one.
                    let key = bindings.first_key(command).filter(|_| panel.is_none());
                    if let Some(key) = key.and_then(format_accelerator) {
                        item.set_attribute_value("accel", Some(&key.to_variant()));
                    }
                    section.append_item(&item);
                }
                menu.append_section(None, &section);
                if let (Some(panel), 0) = (panel, index) {
                    menu.append_section(None, &self.saved[panel]);
                }
            }
        }
    }

    pub fn is_open(&self) -> bool {
        self.position().is_some()
    }

    fn position(&self) -> Option<usize> {
        self.buttons.iter().position(|menu| menu.is_active())
    }

    fn open(&self, index: usize) {
        if let Some(open) = self.position() {
            if open == index {
                return;
            }
            self.buttons[open].popdown();
        }
        self.buttons[index].popup();
    }

    fn key(&self, key: gdk::Key) -> bool {
        let Some(open) = self.position() else { return false };
        let count = self.buttons.len();
        match key {
            gdk::Key::Left => self.open((open + count - 1) % count),
            gdk::Key::Right => self.open((open + 1) % count),
            _ => {
                let choosing = self.choosing.get();
                if matches!(key, gdk::Key::Shift_L | gdk::Key::Shift_R) {
                    return false;
                }
                self.choosing.set(false);
                let letter = key.to_unicode().map(|c| c.to_ascii_uppercase().to_string());
                let menu = MENUS.iter().position(|menu| Some(menu.0) == letter.as_deref());
                match menu {
                    Some(menu) if choosing => self.open(menu),
                    _ => return false,
                }
            }
        }
        true
    }
}

/// A mouse pointer that only rests where a menu opens must not choose an entry. The entries react
/// to it after it was really moved.
fn ignore_resting_pointer(popover: &gtk::Popover) {
    let first = Rc::new(Cell::new(None));
    let start = Rc::clone(&first);
    popover.connect_show(move |popover| {
        start.set(None);
        if let Some(entries) = popover.child() {
            entries.set_can_target(false);
        }
    });
    let motion = gtk::EventControllerMotion::new();
    let weak = popover.downgrade();
    let moved = move |x: f64, y: f64| {
        let before = first.get();
        if before.is_none() {
            first.set(Some((x, y)));
        } else if before != Some((x, y))
            && let Some(entries) = weak.upgrade().and_then(|popover| popover.child())
        {
            entries.set_can_target(true);
        }
    };
    let entered = moved.clone();
    motion.connect_enter(move |_, x, y| entered(x, y));
    motion.connect_motion(move |_, x, y| moved(x, y));
    popover.add_controller(motion);
}

/// Underlines the letters of the entries. GTK shows them only while Alt is pressed.
fn mark_letters(widget: &gtk::Widget) {
    if let Some(label) = widget.downcast_ref::<gtk::Label>()
        && let Some(place) = label.label().replace("__", " ").find('_')
    {
        let marks = pango::AttrList::new();
        let line = pango::AttrInt::new_underline(pango::Underline::Single);
        let weight = pango::AttrInt::new_weight(pango::Weight::Bold);
        for mut mark in [pango::Attribute::from(line), weight.into()] {
            mark.set_start_index(place as u32);
            mark.set_end_index(place as u32 + 1);
            marks.insert(mark);
        }
        label.set_attributes(Some(&marks));
    }
    let mut child = widget.first_child();
    while let Some(widget) = child {
        mark_letters(&widget);
        child = widget.next_sibling();
    }
}

impl App {
    fn add_action(
        self: &Rc<Self>,
        name: &str,
        state: Option<glib::Variant>,
        call: impl Fn(&Rc<App>) + 'static,
    ) {
        let action = match state {
            Some(state) => gio::SimpleAction::new_stateful(name, None, &state),
            None => gio::SimpleAction::new(name, None),
        };
        let command = name.to_string();
        // Keys, entries and buttons all meet here.
        let call = weak_call(self, move |app| {
            let (here, other) = (app.active_panel().place(), app.other_panel().place());
            match archive::refuses(&command, &here, &other) {
                true => app.show_note(archive::ONLY_READ, None),
                false => call(app),
            }
        });
        action.connect_activate(move |_, _| call());
        self.window.add_action(&action);
    }

    /// An action that gets a name from its entry.
    fn add_choice(
        self: &Rc<Self>,
        name: &str,
        state: Option<&str>,
        call: impl Fn(&Rc<App>, &str) + 'static,
    ) {
        let kind = Some(glib::VariantTy::STRING);
        let action = match state {
            Some(state) => gio::SimpleAction::new_stateful(name, kind, &state.to_variant()),
            None => gio::SimpleAction::new(name, kind),
        };
        let weak = Rc::downgrade(self);
        action.connect_activate(move |_, value| {
            if let (Some(app), Some(value)) = (weak.upgrade(), value.and_then(|v| v.str())) {
                call(&app, value);
            }
        });
        self.window.add_action(&action);
    }

    /// Does what a key or a button stands for.
    pub(super) fn run_command(self: &Rc<Self>, command: &str) {
        match command {
            "menus" => self.toggle_menu(),
            "dark" => {
                let system = self.system_is_dark.get();
                self.change_options(|options| options.colours = options.colours.switch(system));
            }
            "up" => self.active_panel().go_up(),
            "back" => self.active_panel().go_back(),
            "forward" => self.active_panel().go_forward(),
            "refresh-both" => self.panels.iter().for_each(|panel| panel.refresh()),
            "places-left" | "places-right" => {
                self.activate_panel(usize::from(command == "places-right"));
                self.active_panel().open_places();
            }
            _ => self.run_menu_command(command),
        }
    }

    /// Does the same as an entry of the menus. A command for a panel works on the active one.
    fn run_menu_command(&self, command: &str) {
        self.update_menu();
        let is_entry = |entry: &ferro_common::menu::Entry| entry.1 == command;
        let of_panel = MENUS[0].2.iter().copied().flatten().any(is_entry);
        let action = action_name(command, of_panel.then(|| self.active.get()));
        let (name, value) = match action.split_once("::") {
            Some((name, value)) => (name, Some(value.to_variant())),
            None => (action.as_str(), None),
        };
        gio::prelude::ActionGroupExt::activate_action(&self.window, name, value.as_ref());
    }

    pub(super) fn connect_menu(self: &Rc<Self>) {
        let actions: [(&str, Command); 32] = [
            ("copy", |app| app.request_transfer(false)),
            ("move", |app| app.request_transfer(true)),
            ("rename", App::request_rename),
            ("new-folder", App::request_new_folder),
            ("view", App::view_file),
            ("edit", App::edit_file),
            ("trash", App::request_trash),
            ("delete", App::request_delete),
            ("undo", App::undo_last_job),
            ("history", App::show_history),
            ("jobs", |app| app.jobs.show_list()),
            ("exit", |app| app.window.close()),
            ("swap", App::swap_panels),
            ("same-folder", App::show_same_folder),
            ("command-line", |app| app.type_command("")),
            ("output", App::toggle_output),
            ("stop", App::stop_command),
            ("larger", |app| app.move_divider(1)),
            ("smaller", |app| app.move_divider(-1)),
            ("open-connection", |app| app.show_connections(false)),
            ("new-connection", App::new_connection),
            ("connection-settings", |app| app.show_connections(true)),
            ("ssh-keys", |app| app.show_keys(None)),
            ("sharing", App::show_sharing),
            ("open-vscode", |app| app.open_in_vscode(false)),
            ("map-drive", App::map_drive),
            ("unmap-drives", App::unmap_drives),
            ("copying", App::show_copying),
            ("layout", App::show_layout),
            ("file-list", App::show_file_list),
            ("confirmation", App::show_confirmation),
            ("colours", App::show_colours),
        ];
        for (name, call) in actions {
            self.add_action(name, None, call);
        }
        self.add_action("jump", None, App::start_jump);
        self.add_action("open-archive", None, App::open_archive);
        for name in [
            "find",
            "permissions",
            "new-link",
            "folder-size",
            "mark-pattern",
            "unmark-pattern",
            "invert",
            "compare",
        ] {
            self.add_action(name, None, |app| app.start_tool(name));
        }
        self.add_action("keys", None, App::show_all_keys);
        self.add_action("change-keys", None, |app| app.show_bindings("", ""));
        self.add_action("about", None, |app| app.show_about(Page::Notes));
        self.add_action("hidden", Some(false.to_variant()), App::toggle_hidden);

        // The entries of a panel make it the active one first.
        let panel_actions: [(&str, Command); 7] = [
            ("link", |app| app.show_address_form("")),
            ("disconnect", App::disconnect_shown),
            ("places", |app| app.active_panel().open_places()),
            ("go-to", |app| app.active_panel().edit_address()),
            ("refresh", |app| app.active_panel().refresh()),
            ("filter", |app| app.start_tool("filter")),
            ("favourites", |app| app.start_tool("favourites")),
        ];
        for index in 0..2 {
            for (name, call) in panel_actions {
                self.add_action(&format!("{name}-{index}"), None, move |app| {
                    app.activate_panel(index);
                    call(app);
                });
            }
            self.add_action(&format!("reverse-{index}"), Some(false.to_variant()), move |app| {
                app.activate_panel(index);
                let (name, reverse) = app.active_panel().order();
                app.active_panel().sort(&name, !reverse);
            });
            self.add_choice(&format!("sort-{index}"), Some("Name"), move |app, name| {
                app.activate_panel(index);
                app.active_panel().sort(name, app.active_panel().order().1);
            });
            self.add_choice(&format!("saved-{index}"), None, move |app, name| {
                app.activate_panel(index);
                app.goal.take();
                app.open_saved(name);
            });
        }
        self.update_menu();

        for button in &self.menus.buttons {
            let changed = weak_call(self, |app| {
                app.update_menu();
                if app.menus.is_open() {
                    app.menus.row.add_css_class("open");
                    for popover in app.menus.buttons.iter().filter_map(|menu| menu.popover()) {
                        mark_letters(popover.upcast_ref());
                    }
                } else {
                    app.menus.row.remove_css_class("open");
                }
            });
            button.connect_active_notify(move |_| changed());
            let Some(popover) = button.popover() else { continue };
            let closed = weak_call(self, |app| {
                // An entry may have opened something else that needs the focus.
                let busy = app.sheets.is_open()
                    || app.menus.is_open()
                    || app.active_panel().is_busy()
                    || app.command.has_focus()
                    || app.command.output_has_focus();
                if !busy {
                    app.active_panel().focus();
                }
            });
            popover.connect_closed(move |_| closed());
            ignore_resting_pointer(&popover);
            let keys = gtk::EventControllerKey::new();
            keys.set_propagation_phase(gtk::PropagationPhase::Capture);
            let weak = Rc::downgrade(self);
            keys.connect_key_pressed(move |_, key, _, _| {
                match weak.upgrade().is_some_and(|app| app.menus.key(key)) {
                    true => glib::Propagation::Stop,
                    false => glib::Propagation::Proceed,
                }
            });
            popover.add_controller(keys);
        }
    }

    /// Opens the menu of the active panel, or closes the open menu. GTK selects the first entry.
    pub(super) fn toggle_menu(&self) {
        match self.menus.position() {
            Some(open) => self.menus.buttons[open].popdown(),
            None => {
                self.menus.choosing.set(true);
                let mine = MENUS.iter().position(|menu| menu.3 == Some(self.active.get()));
                self.menus.open(mine.unwrap_or(0));
            }
        }
    }

    /// Brings marks, saved connections and unusable entries up to date.
    pub(super) fn update_menu(&self) {
        for panel in &self.panels {
            panel.set_servers(&self.connections.borrow());
        }
        let action =
            |name: &str| self.window.lookup_action(name).and_downcast::<gio::SimpleAction>();
        let state = |name: &str, state: glib::Variant| {
            if let Some(action) = action(name) {
                action.set_state(&state);
            }
        };
        state("hidden", self.options.borrow().hidden_files.to_variant());
        if let Some(action) = action("stop") {
            action.set_enabled(self.command.is_running());
        }
        for (index, panel) in self.panels.iter().enumerate() {
            let (name, reverse) = panel.order();
            state(&format!("sort-{index}"), name.to_variant());
            state(&format!("reverse-{index}"), reverse.to_variant());
            if let Some(action) = action(&format!("disconnect-{index}")) {
                action.set_enabled(!panel.place().is_local());
            }
        }

        // The windows for connections report a file that cannot be read.
        let profiles = self.settings.load().unwrap_or_default();
        let names: Vec<String> = profiles.into_iter().take(9).map(|p| p.name).collect();
        // An entry must not vanish while it is used, so the list changes only if it has to.
        if *self.menus.names.borrow() == names {
            return;
        }
        for (index, menu) in self.menus.saved.iter().enumerate() {
            menu.remove_all();
            for (number, name) in (1..).zip(&names) {
                let label = format!("_{number}  {}", name.replace('_', "__"));
                let item = gio::MenuItem::new(Some(&label), None);
                let action = format!("win.saved-{index}");
                item.set_action_and_target_value(Some(&action), Some(&name.to_variant()));
                menu.append_item(&item);
            }
        }
        *self.menus.names.borrow_mut() = names;
    }

    pub(super) fn swap_panels(self: &Rc<Self>) {
        let [left, right] = [self.panels[0].place(), self.panels[1].place()];
        self.panels[0].open_place(right);
        self.panels[1].open_place(left);
    }

    pub(super) fn show_same_folder(self: &Rc<Self>) {
        self.other_panel().open_place(self.active_panel().place());
    }

    pub(super) fn move_divider(self: &Rc<Self>, direction: i32) {
        self.split.set_position(self.split.position() + direction * 40);
    }

    /// Every key, because hints under the mouse pointer do not help at the keyboard.
    pub(super) fn show_all_keys(self: &Rc<Self>) {
        let mut sheet = Sheet::new("Keys", "");
        let grid = gtk::Grid::builder().row_spacing(5).column_spacing(24).build();
        let mut rows: Vec<(String, String)> =
            OTHER_KEYS.iter().map(|(key, name)| (key.to_string(), name.to_string())).collect();
        let bindings = self.bindings.borrow();
        let with_key = bindings.all().iter().filter(|binding| !binding.keys.is_empty());
        rows.extend(with_key.map(|binding| (binding.describe_keys(), binding.name.clone())));
        let half = rows.len().div_ceil(2);
        for (index, (key, name)) in rows.iter().enumerate() {
            let (column, line) = ((index / half * 2) as i32, (index % half) as i32);
            let label = gtk::Label::builder().label(key).xalign(0.0).css_classes(["key-name"]);
            grid.attach(&label.build(), column, line, 1, 1);
            let label = gtk::Label::builder().label(name).xalign(0.0);
            grid.attach(&label.build(), column + 1, line, 1, 1);
        }
        sheet.add(&grid);
        // Escape presses the first button.
        sheet.button(&self.sheets, "Close", Look::Main, || {});
        let about = weak_call(self, |app| app.show_about(Page::Notes));
        sheet.button(&self.sheets, "About Ferro", Look::Plain, about);
        let change = weak_call(self, |app| app.show_bindings("", ""));
        sheet.button(&self.sheets, "Change keys", Look::Plain, change);
        self.sheets.show(sheet);
    }

    /// Version, and the release notes or the licence.
    pub(super) fn show_about(self: &Rc<Self>, page: Page) {
        let mut sheet = Sheet::new(&about::title(), &about::summary());
        let text = gtk::TextView::builder().editable(false).cursor_visible(false);
        let text = text.wrap_mode(gtk::WrapMode::WordChar).accepts_tab(false).build();
        text.buffer().set_text(&page.text());
        let scroll = gtk::ScrolledWindow::builder().child(&text).css_classes(["page"]);
        sheet.add(&scroll.width_request(560).height_request(340).build());
        sheet.button(&self.sheets, "Close", Look::Main, || {});
        let other = weak_call(self, move |app| app.show_about(page.other()));
        sheet.button(&self.sheets, page.other().name(), Look::Plain, other);
        // The arrow keys scroll at once.
        sheet.focus_on(&text);
        self.sheets.show(sheet);
    }
}
