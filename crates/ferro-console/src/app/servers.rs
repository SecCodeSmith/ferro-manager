//! Opening, saving and closing connections.

use std::path::PathBuf;
use std::sync::Arc;

use ferro_common::ask::{self, Look};
use ferro_common::format;
use ferro_remote::{
    Connection, Error, Handshake, Keys, Login, Place, Profile, Trust, Zeroizing, connect,
};

use super::App;
use crate::dialog::{Dialog, names};
use crate::panel::Panel;
use crate::sys::read_user_name;

pub(super) fn words(error: &Error) -> String {
    format::sentence(&error.to_string())
}

impl App {
    /// The open connection to this address, unless it was lost.
    pub(super) fn opened_as(&self, profile: &Profile) -> Option<Arc<Connection>> {
        let same = |c: &&Arc<Connection>| c.profile().address() == profile.address();
        self.connections.iter().filter(same).find(|c| !c.is_lost()).cloned()
    }

    // ----- Saved connections -----

    pub(super) fn show_connections(&mut self, manage: bool) {
        self.show_connections_at(manage, None);
    }

    fn show_connections_at(&mut self, manage: bool, chosen: Option<&str>) {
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
        let row = |profile: &Profile| {
            let login = match &profile.login {
                Login::Agent => "SSH agent".to_string(),
                Login::Key(path) => format!("key {}", format::name(path)),
                Login::Password => "password".to_string(),
            };
            let open = if self.opened_as(profile).is_some() { "  ·  connected" } else { "" };
            (profile.name.clone(), format!("{}  ·  {login}{open}", profile.address()))
        };
        let at = profiles.iter().position(|p| Some(p.name.as_str()) == chosen).unwrap_or(0);
        let mut dialog = Dialog::new(title, text)
            .list(profiles.iter().map(row).collect(), at)
            .close("Close", Look::Plain);
        let look = if profiles.is_empty() { Look::Main } else { Look::Plain };
        dialog = dialog.button("New", look, move |app, _| app.edit_connection(None, manage));
        if !profiles.is_empty() {
            let (second, main) = if manage { ("Remove", "Edit") } else { ("Disconnect", "Open") };
            let any_open = profiles.iter().any(|profile| self.opened_as(profile).is_some());
            let all = profiles.clone();
            if manage || any_open {
                dialog = dialog.button(second, Look::Plain, move |app, dialog| {
                    let profile = &all[dialog.chosen(0)];
                    match app.opened_as(profile) {
                        _ if manage => app.remove_connection(profile),
                        Some(connection) => app.disconnect(&connection),
                        None => {
                            app.show_form_again(dialog, &format!("{} is not open.", profile.name))
                        }
                    }
                });
            }
            dialog = dialog.button(main, Look::Main, move |app, dialog| {
                let profile = profiles[dialog.chosen(0)].clone();
                match manage {
                    true => app.edit_connection(Some(profile), true),
                    false => app.open_connection(profile),
                }
            });
        }
        self.show_dialog(dialog.start());
    }

    fn remove_connection(&mut self, profile: &Profile) {
        let title = format!("Remove {}?", profile.name);
        let text = "Only the saved address is removed. Files on the server and your keys stay.";
        let name = profile.name.clone();
        let dialog = Dialog::new(&title, text)
            .button("Cancel", Look::Plain, |app, _| app.show_connections(true))
            .button("Remove", Look::Main, move |app, _| match app.settings.remove(&name) {
                Ok(()) => app.show_connections(true),
                Err(e) => app.show_error("The connection was not removed", &e),
            });
        self.show_dialog(dialog.start());
    }

    /// Every way to log in: the keys, the agent and a password.
    fn list_logins(&self, chosen: Option<&Login>) -> (Vec<Login>, Vec<String>, usize) {
        let keys = self.keys.list().unwrap_or_default();
        let mut paths: Vec<PathBuf> = keys.into_iter().map(|key| key.path).collect();
        if let Some(Login::Key(path)) = chosen
            && !paths.contains(path)
        {
            paths.push(path.clone());
        }
        let mut names: Vec<_> =
            names(&paths).into_iter().map(|name| format!("Key {name}")).collect();
        names.extend(["SSH agent".into(), "Password".into()]);
        // Without a key a password is the most likely way.
        let first = if paths.is_empty() { 1 } else { 0 };
        let mut logins: Vec<_> = paths.into_iter().map(Login::Key).collect();
        logins.extend([Login::Agent, Login::Password]);
        let at = chosen.and_then(|login| logins.iter().position(|other| other == login));
        (logins, names, at.unwrap_or(first))
    }

    /// The form for one connection. Afterwards the list appears again.
    pub(super) fn edit_connection(&mut self, old: Option<Profile>, manage: bool) {
        let (logins, ways, at) = self.list_logins(old.as_ref().map(|old| &old.login));
        let title = if old.is_some() { "Edit connection" } else { "New connection" };
        let before = old.as_ref().map(|old| old.name.clone());
        let text = |read: fn(&Profile) -> String| old.as_ref().map(read).unwrap_or_default();
        let port = old.as_ref().map_or(22, |old| old.port).to_string();
        let name = if old.is_some() { text(|p| p.user.clone()) } else { read_user_name() };
        let back = before.clone();
        let dialog = Dialog::new(title, "")
            .text("Name", &text(|p| p.name.clone()), "Web server")
            .text("Host", &text(|p| p.host.clone()), "example.org")
            .text("Port", &port, "22")
            .text("User", &name, "")
            .text("First folder", &text(|p| p.folder.clone()), "home folder on the server")
            .choice("Log in with", ways, at)
            .button("Cancel", Look::Plain, move |app, _| {
                app.show_connections_at(manage, back.as_deref());
            })
            .button("Save", Look::Main, move |app, dialog| {
                let value = |index| dialog.value(index).trim().to_string();
                let profile = Profile {
                    name: value(0),
                    host: value(1),
                    port: value(2).parse().unwrap_or(0),
                    user: value(3),
                    folder: value(4),
                    login: logins[dialog.chosen(5)].clone(),
                };
                let name = profile.name.clone();
                match app.settings.save(before.as_deref(), profile) {
                    Ok(()) => app.show_connections_at(manage, Some(&name)),
                    Err(e) => app.show_form_again(dialog, &words(&e)),
                }
            });
        self.show_dialog(dialog.start());
    }

    // ----- Opening -----

    pub(super) fn open_saved(&mut self, name: &str) {
        match self.settings.find(name) {
            Ok(Some(profile)) => self.open_connection(profile),
            Ok(None) => {}
            Err(e) => self.show_error("The connections cannot be read", &e),
        }
    }

    /// Opens a folder on a server by the name of its connection.
    pub(super) fn open_on_server(&mut self, name: &str, path: PathBuf) {
        // A server can be open without being saved.
        let open = self.connections.iter().find(|c| c.profile().name == name);
        let open = open.map(|connection| connection.profile().clone());
        let profile = match self.settings.find(name) {
            Ok(saved) => saved.or(open),
            Err(e) => return self.show_error("The connections cannot be read", &e),
        };
        let Some(profile) = profile else {
            return self.show_note(&ask::describe_missing_connection(name));
        };
        if let Some(connection) = self.opened_as(&profile) {
            return self.active_panel().open_place(Place::on(&connection, path));
        }
        let name = profile.name.clone();
        self.open_connection(profile);
        self.goal = Some((name, path));
    }

    /// Opens a saved connection, or asks how to log in at a new address.
    pub fn open_server(&mut self, name_or_address: &str) {
        match self.settings.find(name_or_address) {
            Ok(Some(profile)) => self.open_connection(profile),
            Ok(None) => self.show_address_form(name_or_address),
            Err(e) => self.show_error("The connections cannot be read", &e),
        }
    }

    /// Asks for an address and opens it in the active panel, without saving it first.
    pub(super) fn show_address_form(&mut self, address: &str) {
        let (logins, ways, at) = self.list_logins(None);
        let side = if self.active == 0 { "left" } else { "right" };
        let dialog = Dialog::new("SSH link", &format!("The server appears in the {side} panel."))
            .text("Address", address, "user@server:port/folder")
            .choice("Log in with", ways, at)
            .check("Save it in the menu", false)
            .close("Cancel", Look::Plain)
            .button("Connect", Look::Main, move |app, dialog| {
                let login = logins[dialog.chosen(1)].clone();
                let profile = Profile::from_address(dialog.value(0), &read_user_name(), login);
                let saved = profile.and_then(|profile| {
                    if dialog.is_on(2) {
                        app.settings.save(None, profile.clone())?;
                    }
                    Ok(profile)
                });
                match saved {
                    Ok(profile) => app.open_connection(profile),
                    Err(e) => app.show_form_again(dialog, &words(&e)),
                }
            });
        self.show_dialog(dialog.start());
    }

    /// Runs slow work behind a dialog with a cancel button. After a cancel nothing happens.
    pub(super) fn wait_for<T: Send + 'static>(
        &mut self,
        title: &str,
        work: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&mut App, T) + Send + 'static,
    ) {
        let dialog = Dialog::new(title, "This can take a few seconds.");
        let id = self.show_dialog(dialog.close("Cancel", Look::Plain).start());
        self.run_in_background(work, move |app, result| {
            if let Some(index) = app.dialogs.iter().position(|dialog| dialog.id == id) {
                app.dialogs.remove(index);
                then(app, result);
            }
        });
    }

    fn open_connection(&mut self, profile: Profile) {
        // It can be left from connecting that was cancelled.
        self.goal = None;
        if let Some(connection) = self.opened_as(&profile) {
            let place = Place::on(&connection, connection.first_folder());
            return self.active_panel().open_place(place);
        }
        let title = format!("Connecting to {}", profile.name);
        let (ssh, target) = (self.keys.folder().to_path_buf(), profile.clone());
        self.wait_for(
            &title,
            move || connect(&target, &ssh),
            move |app, result| match result {
                Ok(handshake) => app.check_host(handshake, profile),
                Err(e) => app.not_connected(&profile, &e),
            },
        );
    }

    fn not_connected(&mut self, profile: &Profile, error: &Error) {
        self.show_error(&format!("{} was not opened", profile.name), error);
    }

    fn check_host(&mut self, handshake: Handshake, profile: Profile) {
        let Some((title, text)) = ask::describe_host(handshake.trust(), &profile.host) else {
            return self.log_in(Arc::new(handshake), profile, "");
        };
        let print = ("Fingerprint".to_string(), handshake.fingerprint());
        let dialog = Dialog::new(&title, &text).facts([print].into_iter());
        if !matches!(handshake.trust(), Trust::New) {
            self.show_dialog(dialog.close("Close", Look::Main).start_main());
            return;
        }
        let handshake = std::cell::RefCell::new(Some(handshake));
        let dialog = dialog.close("Cancel", Look::Plain);
        let dialog = dialog.button("Trust and connect", Look::Main, move |app, _| {
            let Some(mut handshake) = handshake.take() else { return };
            match handshake.accept() {
                Ok(()) => app.log_in(Arc::new(handshake), profile.clone(), ""),
                Err(e) => app.not_connected(&profile, &e),
            }
        });
        self.show_dialog(dialog.start_safe());
    }

    /// Asks for the password or passphrase, if one is needed. `error` tells why the last one failed.
    fn log_in(&mut self, handshake: Arc<Handshake>, profile: Profile, error: &str) {
        let (title, field) = match &profile.login {
            Login::Password => (format!("Password for {}", profile.address()), "Password"),
            Login::Key(path) => match Keys::is_protected(path) {
                Ok(true) => (format!("Passphrase of {}", format::name(path)), "Passphrase"),
                Ok(false) => return self.send_login(handshake, profile, Zeroizing::default()),
                Err(e) => return self.not_connected(&profile, &e),
            },
            Login::Agent => return self.send_login(handshake, profile, Zeroizing::default()),
        };
        let mut dialog = Dialog::new(&title, ask::USED_ONCE)
            .secret(field)
            .close("Cancel", Look::Plain)
            .button("Log in", Look::Main, move |app, dialog| {
                let secret = Zeroizing::new(dialog.value(0).to_string());
                app.send_login(Arc::clone(&handshake), profile.clone(), secret);
            });
        dialog.error = error.into();
        self.show_dialog(dialog.start());
    }

    fn send_login(
        &mut self,
        handshake: Arc<Handshake>,
        profile: Profile,
        secret: Zeroizing<String>,
    ) {
        let title = format!("Logging in to {}", profile.name);
        let (shake, asked) = (Arc::clone(&handshake), !secret.is_empty());
        self.wait_for(
            &title,
            move || shake.login(&secret),
            move |app, result| match result {
                Ok(connection) => app.use_connection(connection),
                Err(e) if asked => app.log_in(handshake, profile, &words(&e)),
                Err(e) => app.not_connected(&profile, &e),
            },
        );
    }

    pub(super) fn use_connection(&mut self, connection: Arc<Connection>) {
        let address = connection.profile().address();
        let lost =
            |other: &Arc<Connection>| other.profile().address() == address && other.is_lost();
        let old: Vec<_> = self.connections.iter().filter(|c| lost(c)).cloned().collect();
        self.connections.retain(|other| !lost(other));
        self.connections.push(Arc::clone(&connection));
        let shown = |panel: &Panel| {
            let server = panel.place.server.as_ref();
            server.is_some_and(|s| old.iter().any(|old| Arc::ptr_eq(s, old)))
        };
        // After a lost connection the panels stay where they were.
        let again = self.panels.iter().any(shown);
        for old in &old {
            self.panels
                .iter_mut()
                .for_each(|panel| panel.forget_connection(old, Some(&connection)));
        }
        let goal = self.goal.take().filter(|(name, _)| *name == connection.profile().name);
        if let Some((_, path)) = goal {
            self.active_panel().open_place(Place::on(&connection, path));
        } else if !again {
            self.active_panel().open_place(Place::on(&connection, connection.first_folder()));
        }
        self.show_note(&format!("Connected to {}.", connection.profile().name));
        self.save_waiting_files(&connection);
        self.share_connection(&connection);
    }

    // ----- Closing -----

    /// Closes the connection in the active panel, or in the other one.
    pub(super) fn disconnect_shown(&mut self) {
        let shown = [self.active, 1 - self.active];
        let shown = shown.iter().find_map(|index| self.panels[*index].place.server.clone());
        match shown.or_else(|| self.connections.first().cloned()) {
            Some(connection) => self.disconnect(&connection),
            None => self.show_note("No connection is open."),
        }
    }

    fn disconnect(&mut self, connection: &Arc<Connection>) {
        if !self.jobs.iter().any(|running| running.job.ends().use_connection(connection)) {
            return self.close_connection(connection);
        }
        let title = format!("A job with {} is still running", connection.profile().name);
        let text = "If you disconnect now, it stops. An unfinished file can stay on the server.";
        let connection = Arc::clone(connection);
        let dialog = Dialog::new(&title, text).close("Stay connected", Look::Main);
        let dialog = dialog.button("Disconnect", Look::Plain, move |app, _| {
            app.close_connection(&connection);
        });
        self.show_dialog(dialog.start());
    }

    pub(super) fn close_connection(&mut self, connection: &Arc<Connection>) {
        self.stop_sharing(connection);
        connection.close();
        self.connections.retain(|other| !Arc::ptr_eq(other, connection));
        self.panels.iter_mut().for_each(|panel| panel.forget_connection(connection, None));
        self.show_note(&format!("Disconnected from {}.", connection.profile().name));
    }
}
