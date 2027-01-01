//! The windows for connections: opening, closing and settings.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use ferro_remote::{
    Connection, Error, Handshake, Key, Keys, Login, Place, Profile, Trust, connect,
};
use gtk::glib;
use gtk::prelude::*;

use super::{App, weak_call};
use crate::sheet::{Look, Sheet, Then, paragraph};
use crate::{ask, format, slow};

/// Runs slow work on another thread.
pub(super) async fn run_in_background<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    let result = slow::run(work).await;
    result.unwrap_or_else(|| Err(Error::Server("an internal error occurred".into())))
}

pub(super) fn words(error: &Error) -> String {
    format::sentence(&error.to_string())
}

/// Text fields below each other, with their names on the left.
pub(super) struct Form {
    pub grid: gtk::Grid,
    rows: Cell<i32>,
}

impl Form {
    pub fn new() -> Self {
        let grid = gtk::Grid::builder().row_spacing(10).column_spacing(14).css_classes(["form"]);
        Self { grid: grid.build(), rows: Cell::new(0) }
    }

    pub fn add(&self, name: &str, field: &impl IsA<gtk::Widget>) -> gtk::Label {
        let label = gtk::Label::builder().label(name).xalign(0.0).mnemonic_widget(field).build();
        let row = self.rows.replace(self.rows.get() + 1);
        field.set_hexpand(true);
        self.grid.attach(&label, 0, row, 1, 1);
        self.grid.attach(field, 1, row, 1, 1);
        label
    }

    pub fn entry(&self, name: &str, text: &str, hint: &str) -> gtk::Entry {
        let entry = gtk::Entry::builder().text(text).placeholder_text(hint);
        let entry = entry.activates_default(true).width_chars(32).build();
        self.add(name, &entry);
        entry
    }

    pub fn secret(&self, name: &str) -> gtk::PasswordEntry {
        let entry = gtk::PasswordEntry::builder().show_peek_icon(true).activates_default(true);
        let entry = entry.width_chars(32).build();
        self.add(name, &entry);
        entry
    }
}

/// One row with a name, a remark and a mark on the right.
pub(super) fn row(name: &str, remark: &str, mark: &str) -> gtk::ListBoxRow {
    let line = |text: &str, class: &str| {
        let label = gtk::Label::builder().label(text).xalign(0.0).css_classes([class]);
        label.ellipsize(gtk::pango::EllipsizeMode::Middle).max_width_chars(56).build()
    };
    let words = gtk::Box::new(gtk::Orientation::Vertical, 2);
    words.set_hexpand(true);
    words.append(&line(name, "name"));
    words.append(&line(remark, "quiet"));
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 24);
    row.append(&words);
    if !mark.is_empty() {
        row.append(&gtk::Label::builder().label(mark).css_classes(["open"]).build());
    }
    gtk::ListBoxRow::builder().child(&row).build()
}

pub(super) fn scrolling(list: &gtk::ListBox) -> gtk::ScrolledWindow {
    let scroll = gtk::ScrolledWindow::builder().child(list).propagate_natural_height(true);
    let scroll = scroll.hscrollbar_policy(gtk::PolicyType::Never).max_content_height(340);
    scroll.min_content_width(440).css_classes(["facts"]).build()
}

/// Selects a row and gives it the focus when the sheet opens.
pub(super) fn choose(sheet: &mut Sheet, list: &gtk::ListBox, index: usize) {
    if let Some(row) = list.row_at_index(index as i32) {
        list.select_row(Some(&row));
        sheet.focus_on(&row);
    }
    sheet.leave_list_with_tab(list);
}

/// The key file as a choice, for a form.
struct KeyChoice {
    field: gtk::DropDown,
    paths: Vec<PathBuf>,
}

impl KeyChoice {
    fn new(keys: &[Key], chosen: Option<&Path>) -> Self {
        let mut paths: Vec<PathBuf> = keys.iter().map(|key| key.path.clone()).collect();
        if let Some(path) = chosen.filter(|path| !paths.iter().any(|other| other == path)) {
            paths.push(path.into());
        }
        let names: Vec<String> = paths.iter().map(|path| format::name(path)).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let field = gtk::DropDown::from_strings(&names);
        let position = chosen.and_then(|path| paths.iter().position(|other| other == path));
        field.set_selected(position.unwrap_or(0) as u32);
        Self { field, paths }
    }

    fn path(&self) -> PathBuf {
        self.paths.get(self.field.selected() as usize).cloned().unwrap_or_default()
    }
}

impl App {
    /// The open connection to this address, unless it was lost. Name and login can be edited while
    /// it is open.
    pub(super) fn opened_as(&self, profile: &Profile) -> Option<Arc<Connection>> {
        let all = self.connections.borrow();
        all.iter().find(|c| c.profile().address() == profile.address() && !c.is_lost()).cloned()
    }

    /// Lists the saved connections, for opening them or for changing them.
    pub(super) fn show_connections(self: &Rc<Self>, manage: bool) {
        self.show_connections_at(manage, None);
    }

    fn show_connections_at(self: &Rc<Self>, manage: bool, chosen: Option<&str>) {
        let profiles = match self.settings.load() {
            Ok(profiles) => profiles,
            Err(e) => return self.show_error("The connections cannot be read", &e),
        };
        let title = if manage { "Connection settings" } else { "Open connection" };
        let text = match (profiles.is_empty(), manage) {
            (true, _) => "Save the address of a server once, then open it from here.",
            (false, true) => "Passwords are never saved.",
            (false, false) => "The server appears in the active panel.",
        };
        let mut sheet = Sheet::new(title, text);
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).build();
        list.set_activate_on_single_click(false);
        for profile in &profiles {
            let mark = if self.opened_as(profile).is_some() { "Connected" } else { "" };
            let login = match &profile.login {
                Login::Agent => "SSH agent".to_string(),
                Login::Key(path) => format!("key {}", format::name(path)),
                Login::Password => "password".to_string(),
            };
            list.append(&row(&profile.name, &format!("{}  ·  {login}", profile.address()), mark));
        }
        if !profiles.is_empty() {
            sheet.add(&scrolling(&list));
        }

        let profiles = Rc::new(profiles);
        let selected = {
            let (list, profiles) = (list.clone(), Rc::clone(&profiles));
            move || profiles.get(list.selected_row()?.index() as usize).cloned()
        };
        // A call with the selected connection.
        let on = |call: fn(&Rc<App>, Profile)| {
            let selected = selected.clone();
            weak_call(self, move |app| {
                if let Some(profile) = selected() {
                    call(app, profile);
                }
            })
        };
        let sheets = &self.sheets;
        sheet.button(sheets, "Close", Look::Plain, || {});
        let new = weak_call(self, move |app| app.edit_connection(None, manage));
        let look = if profiles.is_empty() { Look::Main } else { Look::Plain };
        let main: Rc<dyn Fn()> = if manage {
            Rc::new(on(|app, profile| app.edit_connection(Some(profile), true)))
        } else {
            Rc::new(on(|app, profile| app.open_connection(profile)))
        };
        sheet.button(sheets, "New connection", look, new);
        if !profiles.is_empty() {
            if manage {
                let remove = on(|app, profile| app.remove_connection(&profile));
                sheet.button(sheets, "Remove", Look::Plain, remove);
            }
            let any_open = profiles.iter().any(|profile| self.opened_as(profile).is_some());
            if !manage && any_open {
                let close = on(|app, profile| match app.opened_as(&profile) {
                    Some(connection) => app.disconnect(&connection),
                    None => app.show_note(&format!("{} is not open.", profile.name), None),
                });
                sheet.button(sheets, "Disconnect", Look::Plain, close);
            }
            let call = Rc::clone(&main);
            let word = if manage { "Edit" } else { "Open" };
            sheet.button(sheets, word, Look::Main, move || call());
            let (sheets, root) = (Rc::downgrade(sheets), sheet.root());
            list.connect_row_activated(move |_, _| {
                if let Some(sheets) = sheets.upgrade() {
                    sheets.dismiss(&root);
                }
                main();
            });
            let index = profiles.iter().position(|p| Some(p.name.as_str()) == chosen);
            choose(&mut sheet, &list, index.unwrap_or(0));
        }
        self.sheets.show(sheet);
    }

    fn remove_connection(self: &Rc<Self>, profile: &Profile) {
        let title = format!("Remove {}?", profile.name);
        let text = "Only the saved address is removed. Files on the server and your keys stay.";
        let mut sheet = Sheet::new(&title, text);
        let back = weak_call(self, |app| app.show_connections(true));
        sheet.button(&self.sheets, "Cancel", Look::Plain, back);
        let name = profile.name.clone();
        let remove = weak_call(self, move |app| match app.settings.remove(&name) {
            Ok(()) => app.show_connections(true),
            Err(e) => app.show_error("The connection was not removed", &e),
        });
        sheet.button(&self.sheets, "Remove", Look::Main, remove);
        self.sheets.show(sheet);
    }

    /// The form for one connection. Afterwards the list appears again.
    fn edit_connection(self: &Rc<Self>, old: Option<Profile>, manage: bool) {
        let keys = self.keys.list().unwrap_or_default();
        let user = glib::user_name().to_string_lossy().into_owned();
        // A key is the best choice for a new connection, if there is one.
        let login = match keys.first() {
            Some(key) => Login::Key(key.path.clone()),
            None => Login::Password,
        };
        let shown = old.clone().unwrap_or(Profile {
            name: String::new(),
            host: String::new(),
            port: 22,
            user,
            folder: String::new(),
            login,
        });
        let title = if old.is_some() { "Edit connection" } else { "New connection" };
        let mut sheet = Sheet::new(title, "");
        let form = Form::new();
        let name = form.entry("Name", &shown.name, "Web server");
        let host = form.entry("Host", &shown.host, "example.org");
        let port = form.entry("Port", &shown.port.to_string(), "22");
        let user = form.entry("User", &shown.user, "");
        let folder = form.entry("First folder", &shown.folder, "home folder on the server");
        let ways = gtk::DropDown::from_strings(&["SSH key", "SSH agent", "Password"]);
        form.add("Log in with", &ways);
        let chosen = match &shown.login {
            Login::Key(path) => Some(path.as_path()),
            _ => None,
        };
        let key = KeyChoice::new(&keys, chosen);
        let key_label = form.add("Key", &key.field);
        let hint = paragraph("There are no keys yet. Create one with F9, SSH keys.");
        let has_keys = !key.paths.is_empty();
        let show = {
            let (field, hint) = (key.field.clone(), hint.clone());
            move |ways: &gtk::DropDown| {
                let on = ways.selected() == 0;
                field.set_visible(on && has_keys);
                key_label.set_visible(on && has_keys);
                hint.set_visible(on && !has_keys);
            }
        };
        ways.set_selected(match shown.login {
            Login::Key(_) => 0,
            Login::Agent => 1,
            Login::Password => 2,
        });
        show(&ways);
        ways.connect_selected_notify(show);
        sheet.add(&form.grid);
        sheet.add(&hint);

        let before = old.as_ref().map(|old| old.name.clone());
        let back = {
            let before = before.clone();
            weak_call(self, move |app| app.show_connections_at(manage, before.as_deref()))
        };
        sheet.button(&self.sheets, "Cancel", Look::Plain, back);
        let first = name.clone();
        let app = Rc::downgrade(self);
        let save = move || {
            let profile = Profile {
                name: name.text().trim().to_string(),
                host: host.text().trim().to_string(),
                port: port.text().trim().parse().unwrap_or(0),
                user: user.text().trim().to_string(),
                folder: folder.text().trim().to_string(),
                login: match ways.selected() {
                    0 => Login::Key(key.path()),
                    1 => Login::Agent,
                    _ => Login::Password,
                },
            };
            let (app, before) = (app.upgrade(), before.clone());
            async move {
                let app = app.ok_or_else(String::new)?;
                let name = profile.name.clone();
                app.settings.save(before.as_deref(), profile).map_err(|e| words(&e))?;
                let then: Then = Box::new(move || app.show_connections_at(manage, Some(&name)));
                Ok(then)
            }
        };
        sheet.submit(&self.sheets, "Save", Look::Main, save);
        sheet.focus_on(&first);
        self.sheets.show(sheet);
    }

    pub(super) fn new_connection(self: &Rc<Self>) {
        self.edit_connection(None, false);
    }

    // ----- Opening -----

    pub(super) fn open_saved(self: &Rc<Self>, name: &str) {
        match self.settings.find(name) {
            Ok(Some(profile)) => self.open_connection(profile),
            Ok(None) => {}
            Err(e) => self.show_error("The connections cannot be read", &e),
        }
    }

    /// Opens a folder on a server by the name of its connection.
    pub(super) fn open_on_server(self: &Rc<Self>, name: &str, path: PathBuf) {
        // A server can be open without being saved.
        let find = |c: &&Arc<Connection>| c.profile().name == name;
        let open = self.connections.borrow().iter().find(find).map(|c| c.profile().clone());
        let profile = match self.settings.find(name) {
            Ok(saved) => saved.or(open),
            Err(e) => return self.show_error("The connections cannot be read", &e),
        };
        let Some(profile) = profile else {
            return self.show_note(&ask::describe_missing_connection(name), None);
        };
        if let Some(connection) = self.opened_as(&profile) {
            return self.active_panel().open_place(Place::on(&connection, path));
        }
        let name = profile.name.clone();
        self.open_connection(profile);
        self.goal.replace(Some((name, path)));
    }

    /// Opens a saved connection, or asks how to log in at a new address.
    pub(super) fn open_server(self: &Rc<Self>, name_or_address: &str) {
        match self.settings.find(name_or_address) {
            Ok(Some(profile)) => self.open_connection(profile),
            Ok(None) => self.show_address_form(name_or_address),
            Err(e) => self.show_error("The connections cannot be read", &e),
        }
    }

    /// Asks for an address and opens it in the active panel, without saving it first.
    pub(super) fn show_address_form(self: &Rc<Self>, address: &str) {
        let keys = self.keys.list().unwrap_or_default();
        let side = if self.active.get() == 0 { "left" } else { "right" };
        let text = format!("The server appears in the {side} panel.");
        let mut sheet = Sheet::new("SSH link", &text);
        let form = Form::new();
        let address = form.entry("Address", address, "user@server:port/folder");
        let mut names: Vec<String> =
            keys.iter().map(|key| format!("Key {}", format::name(&key.path))).collect();
        names.extend(["SSH agent".into(), "Password".into()]);
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let ways = gtk::DropDown::from_strings(&names);
        // Without a key a password is the most likely way.
        ways.set_selected(if keys.is_empty() { 1 } else { 0 });
        form.add("Log in with", &ways);
        sheet.add(&form.grid);
        let keep = gtk::CheckButton::with_label("Save it in the menu");
        keep.add_css_class("all");
        sheet.add(&keep);
        sheet.button(&self.sheets, "Cancel", Look::Plain, || {});
        let (app, field) = (Rc::downgrade(self), address.clone());
        let send = move || {
            let user = glib::user_name().to_string_lossy().into_owned();
            let login = match keys.get(ways.selected() as usize) {
                Some(key) => Login::Key(key.path.clone()),
                None if ways.selected() as usize == keys.len() => Login::Agent,
                None => Login::Password,
            };
            let profile = Profile::from_address(&field.text(), &user, login);
            let (app, keep) = (app.upgrade(), keep.is_active());
            async move {
                let app = app.ok_or_else(String::new)?;
                let profile = profile.map_err(|e| words(&e))?;
                if keep {
                    app.settings.save(None, profile.clone()).map_err(|e| words(&e))?;
                }
                let then: Then = Box::new(move || app.open_connection(profile));
                Ok(then)
            }
        };
        sheet.submit(&self.sheets, "Connect", Look::Main, send);
        sheet.focus_on(&address);
        self.sheets.show(sheet);
    }

    /// Runs slow work behind a sheet with a cancel button. Nothing comes back after a cancel.
    pub(super) async fn wait_for<T: Send + 'static>(
        self: &Rc<Self>,
        title: &str,
        work: impl FnOnce() -> Result<T, Error> + Send + 'static,
    ) -> Option<Result<T, Error>> {
        let mut sheet = Sheet::new(title, "This can take a few seconds.");
        sheet.button(&self.sheets, "Cancel", Look::Plain, || {});
        let root = sheet.root();
        self.sheets.show(sheet);
        let result = run_in_background(work).await;
        self.sheets.dismiss(&root).then_some(result)
    }

    fn open_connection(self: &Rc<Self>, profile: Profile) {
        // It can be left from connecting that was cancelled.
        self.goal.take();
        if let Some(connection) = self.opened_as(&profile) {
            let place = Place::on(&connection, connection.first_folder());
            return self.active_panel().open_place(place);
        }
        let app = Rc::clone(self);
        glib::spawn_future_local(async move {
            let title = format!("Connecting to {}", profile.name);
            let (ssh, target) = (app.keys.folder().to_path_buf(), profile.clone());
            match app.wait_for(&title, move || connect(&target, &ssh)).await {
                Some(Ok(handshake)) => app.check_host(handshake, profile),
                Some(Err(e)) => app.not_connected(&profile, &e),
                None => {}
            }
        });
    }

    fn not_connected(self: &Rc<Self>, profile: &Profile, error: &Error) {
        self.show_error(&format!("{} was not opened", profile.name), error);
    }

    fn check_host(self: &Rc<Self>, handshake: Handshake, profile: Profile) {
        let print = gtk::Label::builder().label(handshake.fingerprint()).selectable(true);
        let print = print.xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::Char);
        let card = gtk::Box::new(gtk::Orientation::Vertical, 4);
        card.add_css_class("card");
        let role = gtk::Label::builder().label("Fingerprint").xalign(0.0).css_classes(["role"]);
        card.append(&role.build());
        // It could take the focus and look like a text field.
        card.append(&print.css_classes(["code"]).focusable(false).build());
        let Some((title, text)) = ask::describe_host(handshake.trust(), &profile.host) else {
            return self.log_in(Arc::new(handshake), profile);
        };
        let mut sheet = Sheet::new(&title, &text);
        sheet.add(&card);
        if matches!(handshake.trust(), Trust::New) {
            sheet.button(&self.sheets, "Cancel", Look::Plain, || {});
            let handshake = std::cell::RefCell::new(Some(handshake));
            let trust = weak_call(self, move |app| {
                let Some(mut handshake) = handshake.borrow_mut().take() else { return };
                match handshake.accept() {
                    Ok(()) => app.log_in(Arc::new(handshake), profile.clone()),
                    Err(e) => app.not_connected(&profile, &e),
                }
            });
            sheet.button(&self.sheets, "Trust and connect", Look::Main, trust);
            sheet.focus_safe();
        } else {
            sheet.button(&self.sheets, "Close", Look::Main, || {});
        }
        self.sheets.show(sheet);
    }

    fn log_in(self: &Rc<Self>, handshake: Arc<Handshake>, profile: Profile) {
        let (title, field) = match &profile.login {
            Login::Password => (format!("Password for {}", profile.address()), "Password"),
            Login::Key(path) => match Keys::is_protected(path) {
                Ok(true) => (format!("Passphrase of {}", format::name(path)), "Passphrase"),
                Ok(false) => return self.log_in_directly(handshake, profile),
                Err(e) => return self.not_connected(&profile, &e),
            },
            Login::Agent => return self.log_in_directly(handshake, profile),
        };
        let mut sheet = Sheet::new(&title, ask::USED_ONCE);
        let form = Form::new();
        let secret = form.secret(field);
        sheet.add(&form.grid);
        sheet.button(&self.sheets, "Cancel", Look::Plain, || {});
        let (app, entry) = (Rc::downgrade(self), secret.clone());
        let send = move || {
            let secret = ferro_remote::Zeroizing::new(entry.text().to_string());
            let (app, handshake) = (app.upgrade(), Arc::clone(&handshake));
            let entry = entry.clone();
            async move {
                let app = app.ok_or_else(String::new)?;
                match run_in_background(move || handshake.login(&secret)).await {
                    Ok(connection) => {
                        let then: Then = Box::new(move || app.use_connection(connection));
                        Ok(then)
                    }
                    Err(e) => {
                        entry.set_text("");
                        entry.grab_focus();
                        Err(words(&e))
                    }
                }
            }
        };
        sheet.submit(&self.sheets, "Log in", Look::Main, send);
        sheet.focus_on(&secret);
        self.sheets.show(sheet);
    }

    fn log_in_directly(self: &Rc<Self>, handshake: Arc<Handshake>, profile: Profile) {
        let app = Rc::clone(self);
        glib::spawn_future_local(async move {
            let title = format!("Logging in to {}", profile.name);
            match app.wait_for(&title, move || handshake.login("")).await {
                Some(Ok(connection)) => app.use_connection(connection),
                Some(Err(e)) => app.not_connected(&profile, &e),
                None => {}
            }
        });
    }

    fn use_connection(self: &Rc<Self>, connection: Arc<Connection>) {
        let name = connection.profile().name.clone();
        let address = connection.profile().address();
        let mut old = Vec::new();
        self.connections.borrow_mut().retain(|other| {
            let same = other.profile().address() == address && other.is_lost();
            if same {
                old.push(Arc::clone(other));
            }
            !same
        });
        self.connections.borrow_mut().push(Arc::clone(&connection));
        self.update_menu();
        let shown = |place: &Place| {
            place.server.as_ref().is_some_and(|s| old.iter().any(|old| Arc::ptr_eq(s, old)))
        };
        // After a lost connection the panels stay where they were.
        let again = self.panels.iter().any(|panel| shown(&panel.place()));
        for old in &old {
            self.panels.iter().for_each(|panel| panel.forget_connection(old, Some(&connection)));
        }
        let goal = self.goal.take().filter(|(goal, _)| *goal == name);
        if let Some((_, path)) = goal {
            self.active_panel().open_place(Place::on(&connection, path));
        } else if !again {
            self.active_panel().open_place(Place::on(&connection, connection.first_folder()));
        }
        self.active_panel().focus();
        self.show_note(&format!("Connected to {name}."), None);
        self.retry_waiting_files(&connection);
        self.share_connection(&connection);
    }

    // ----- Closing -----

    /// Closes the connection in the active panel, or in the other one.
    pub(super) fn disconnect_shown(self: &Rc<Self>) {
        let shown =
            [self.active_panel(), self.other_panel()].into_iter().find_map(|p| p.place().server);
        match shown.or_else(|| self.connections.borrow().first().cloned()) {
            Some(connection) => self.disconnect(&connection),
            None => self.show_note("No connection is open.", None),
        }
    }

    fn disconnect(self: &Rc<Self>, connection: &Arc<Connection>) {
        if !self.jobs.use_connection(connection) {
            return self.close_connection(connection);
        }
        let title = format!("A job with {} is still running", connection.profile().name);
        let text = "If you disconnect now, it stops. An unfinished file can stay on the server.";
        let mut sheet = Sheet::new(&title, text);
        sheet.button(&self.sheets, "Stay connected", Look::Main, || {});
        let connection = Arc::clone(connection);
        let close = weak_call(self, move |app| app.close_connection(&connection));
        sheet.button(&self.sheets, "Disconnect", Look::Plain, close);
        self.sheets.show(sheet);
    }

    fn close_connection(self: &Rc<Self>, connection: &Arc<Connection>) {
        self.stop_sharing(connection);
        connection.close();
        self.connections.borrow_mut().retain(|other| !Arc::ptr_eq(other, connection));
        self.update_menu();
        self.panels.iter().for_each(|panel| panel.forget_connection(connection, None));
        self.active_panel().focus();
        self.show_note(&format!("Disconnected from {}.", connection.profile().name), None);
    }
}
