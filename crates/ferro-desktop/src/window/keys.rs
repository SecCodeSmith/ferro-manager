//! The windows for SSH keys.

use std::path::PathBuf;
use std::rc::Rc;

use ferro_common::ask::{MOVE_TO_TRASH, TRASH};
use ferro_core::Request;
use ferro_remote::{Authorized, Key, Keys, Zeroizing};
use gtk::prelude::*;
use gtk::{gio, glib};

use super::connections::{Form, choose, row, run_in_background, scrolling, words};
use super::{App, weak_call};
use crate::sheet::{Look, Sheet, Then, paragraph};

type KeyCommand = fn(&Rc<App>, Key);

const NOT_THE_SAME: &str = "The two passphrases are not the same.";

impl App {
    /// Lists the keys, with this one selected.
    pub(super) fn show_keys(self: &Rc<Self>, chosen: Option<&str>) {
        let keys = match self.keys.list() {
            Ok(keys) => keys,
            Err(e) => return self.show_error("The keys cannot be read", &e),
        };
        let text = if keys.is_empty() {
            "With a key you can log in without a password. Create one, then allow it on a server."
        } else {
            "The keys in ~/.ssh. Only the public part may be given to others."
        };
        let mut sheet = Sheet::new("SSH keys", text);
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).build();
        for key in &keys {
            let mut remark = vec![key.kind.clone()];
            remark.push(match key.protected {
                Some(true) => "with passphrase".into(),
                Some(false) => "no passphrase".into(),
                None => "old format".into(),
            });
            if !key.comment.is_empty() {
                remark.push(key.comment.clone());
            }
            let mark = if key.exposed { "Others can read it" } else { "" };
            let row = row(&key.name, &remark.join("  ·  "), mark);
            row.set_tooltip_text(Some(&key.fingerprint));
            list.append(&row);
        }

        let keys = Rc::new(keys);
        let selected = {
            let (list, keys) = (list.clone(), Rc::clone(&keys));
            move || keys.get(list.selected_row()?.index() as usize).cloned()
        };
        if !keys.is_empty() {
            sheet.add(&scrolling(&list));
            let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            actions.add_css_class("actions");
            let copy = gtk::Button::with_label("Copy public key");
            {
                let selected = selected.clone();
                copy.connect_clicked(move |button| {
                    if let Some(key) = selected() {
                        button.clipboard().set_text(&key.public);
                        button.set_label("Copied");
                    }
                });
                let copy = copy.clone();
                list.connect_row_selected(move |_, _| copy.set_label("Copy public key"));
            }
            actions.append(&copy);
            let calls: [(&str, KeyCommand); 3] = [
                ("Allow on server", |app, key| app.allow_key(key)),
                ("Passphrase", |app, key| app.change_passphrase(key)),
                (MOVE_TO_TRASH, |app, key| app.trash_key(&key)),
            ];
            for (name, call) in calls {
                let button = gtk::Button::with_label(name);
                let (selected, root) = (selected.clone(), sheet.root());
                let call = weak_call(self, move |app| {
                    if let Some(key) = selected() {
                        app.sheets.dismiss(&root);
                        call(app, key);
                    }
                });
                button.connect_clicked(move |_| call());
                actions.append(&button);
            }
            sheet.add(&actions);
        }
        sheet.button(&self.sheets, "Close", Look::Plain, || {});
        sheet.button(&self.sheets, "Import", Look::Plain, weak_call(self, App::import_key));
        sheet.button(&self.sheets, "New key", Look::Main, weak_call(self, App::new_key));
        if !keys.is_empty() {
            let index = keys.iter().position(|key| Some(key.name.as_str()) == chosen);
            choose(&mut sheet, &list, index.unwrap_or(0));
        }
        self.sheets.show(sheet);
    }

    /// Goes back to the list of keys.
    fn back_to(self: &Rc<Self>, name: &str) -> impl Fn() + 'static {
        let name = name.to_string();
        weak_call(self, move |app| app.show_keys(Some(&name)))
    }

    fn new_key(self: &Rc<Self>) {
        let text = "Ed25519, the kind that OpenSSH recommends. The passphrase protects the key if \
                    somebody copies the file. Without one, leave both fields empty.";
        let mut sheet = Sheet::new("New SSH key", text);
        let form = Form::new();
        let free = |name: &&str| !self.keys.folder().join(name).exists();
        let name = ["id_ed25519", "id_ferro"].into_iter().find(free).unwrap_or_default();
        let name = form.entry("File name", name, "id_work");
        let user = glib::user_name().to_string_lossy().into_owned();
        let comment = format!("{user}@{}", glib::host_name());
        let comment = form.entry("Comment", &comment, "");
        let passphrase = form.secret("Passphrase");
        let again = form.secret("Once more");
        sheet.add(&form.grid);
        sheet.button(&self.sheets, "Cancel", Look::Plain, self.back_to(""));
        let (app, first) = (Rc::downgrade(self), passphrase.clone());
        let create = move || {
            let app = app.upgrade();
            let (name, comment) = (name.text().trim().to_string(), comment.text().to_string());
            let secret = Zeroizing::new(passphrase.text().to_string());
            let same = *secret == again.text().as_str();
            async move {
                let app = app.ok_or_else(String::new)?;
                if !same {
                    return Err(NOT_THE_SAME.to_string());
                }
                let keys = app.keys.clone();
                let key =
                    run_in_background(move || keys.create(&name, comment.trim(), &secret)).await;
                let key = key.map_err(|e| words(&e))?;
                let then: Then = Box::new(move || app.show_keys(Some(&key.name)));
                Ok(then)
            }
        };
        sheet.submit(&self.sheets, "Create", Look::Main, create);
        sheet.focus_on(&first);
        self.sheets.show(sheet);
    }

    fn import_key(self: &Rc<Self>) {
        let dialog = gtk::FileDialog::builder().title("Choose a private key").modal(true).build();
        dialog.set_initial_folder(Some(&gio::File::for_path(ferro_common::home())));
        let app = Rc::clone(self);
        glib::spawn_future_local(async move {
            // An error means that nothing was chosen.
            let file = dialog.open_future(Some(&app.window)).await.ok();
            let Some(path) = file.and_then(|file| file.path()) else {
                return app.show_keys(None);
            };
            let keys = app.keys.clone();
            match run_in_background(move || keys.import(&path)).await {
                Ok(key) => app.show_keys(Some(&key.name)),
                Err(e) => app.show_error("The key was not imported", &e),
            }
        });
    }

    fn change_passphrase(self: &Rc<Self>, key: Key) {
        let title = format!("Passphrase of {}", key.name);
        let Some(protected) = key.protected else {
            let text = "This key has an old format that Ferro can use, but not change. Convert it \
                        with this command:";
            let mut sheet = Sheet::new(&title, text);
            let command = paragraph(&format!("ssh-keygen -p -f ~/.ssh/{}", key.name));
            command.add_css_class("code");
            command.set_selectable(true);
            sheet.add(&command);
            sheet.button(&self.sheets, "Close", Look::Main, self.back_to(&key.name));
            return self.sheets.show(sheet);
        };
        let text = "Leave the new one empty to remove the protection. Nobody can restore a \
                    passphrase that you forget.";
        let mut sheet = Sheet::new(&title, text);
        let form = Form::new();
        let old = protected.then(|| form.secret("Old passphrase"));
        let new = form.secret("New passphrase");
        let again = form.secret("Once more");
        sheet.add(&form.grid);
        sheet.button(&self.sheets, "Cancel", Look::Plain, self.back_to(&key.name));
        let first = old.clone().unwrap_or_else(|| new.clone());
        let app = Rc::downgrade(self);
        let change = move || {
            let read = |entry: &gtk::PasswordEntry| Zeroizing::new(entry.text().to_string());
            let before = old.as_ref().map(read).unwrap_or_default();
            let (after, same) = (read(&new), new.text() == again.text());
            let (app, key) = (app.upgrade(), key.clone());
            async move {
                let app = app.ok_or_else(String::new)?;
                if !same {
                    return Err(NOT_THE_SAME.to_string());
                }
                let path: PathBuf = key.path.clone();
                let done =
                    run_in_background(move || Keys::change_passphrase(&path, &before, &after))
                        .await;
                done.map_err(|e| words(&e))?;
                let then: Then = Box::new(move || app.show_keys(Some(&key.name)));
                Ok(then)
            }
        };
        sheet.submit(&self.sheets, "Change", Look::Main, change);
        sheet.focus_on(&first);
        self.sheets.show(sheet);
    }

    fn allow_key(self: &Rc<Self>, key: Key) {
        let open: Vec<_> =
            self.connections.borrow().iter().filter(|c| !c.is_lost()).cloned().collect();
        let title = format!("Allow {} on a server", key.name);
        if open.is_empty() {
            let text = "Open a connection first, for example with your password. Then Ferro can \
                        add the public key there.";
            let mut sheet = Sheet::new(&title, text);
            sheet.button(&self.sheets, "Back", Look::Plain, self.back_to(&key.name));
            let list = weak_call(self, |app| app.show_connections(false));
            sheet.button(&self.sheets, "Open connection", Look::Main, list);
            return self.sheets.show(sheet);
        }
        let text = "The public key is added to ~/.ssh/authorized_keys of the user. Then everyone \
                    who has the private key can log in there.";
        let mut sheet = Sheet::new(&title, text);
        let form = Form::new();
        let name = |c: &std::sync::Arc<ferro_remote::Connection>| {
            format!("{} ({})", c.profile().name, c.profile().address())
        };
        let names: Vec<String> = open.iter().map(name).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let field = gtk::DropDown::from_strings(&names);
        form.add("Server", &field);
        sheet.add(&form.grid);
        sheet.button(&self.sheets, "Cancel", Look::Plain, self.back_to(&key.name));
        let app = Rc::downgrade(self);
        let allow = move || {
            let connection = open.get(field.selected() as usize).cloned();
            let (app, key) = (app.upgrade(), key.clone());
            async move {
                let (app, connection) = app.zip(connection).ok_or_else(String::new)?;
                let (server, name) = (connection.profile().name.clone(), key.name.clone());
                let result = run_in_background(move || connection.authorize_key(&key)).await;
                let text = match result.map_err(|e| words(&e))? {
                    Authorized::Added => format!("{name} can now log in to {server}."),
                    Authorized::AlreadyThere => format!("{name} was already allowed on {server}."),
                };
                let then: Then = Box::new(move || app.show_note(&text, None));
                Ok(then)
            }
        };
        sheet.submit(&self.sheets, "Allow", Look::Main, allow);
        self.sheets.show(sheet);
    }

    fn trash_key(self: &Rc<Self>, key: &Key) {
        let title = format!("Move {} to {TRASH}?", key.name);
        let bin = if TRASH == "trash" { "the trash" } else { TRASH };
        let text = format!(
            "Servers that accept only this key will not let you in. The private key stays \
             readable in {bin} until you empty it."
        );
        let mut sheet = Sheet::new(&title, &text);
        sheet.button(&self.sheets, "Cancel", Look::Plain, self.back_to(&key.name));
        let files = key.files();
        let trash = weak_call(self, move |app| {
            app.plan_job(Request::Trash(files.clone()), files.clone());
        });
        sheet.button(&self.sheets, MOVE_TO_TRASH, Look::Danger, trash);
        self.sheets.show(sheet);
    }
}
