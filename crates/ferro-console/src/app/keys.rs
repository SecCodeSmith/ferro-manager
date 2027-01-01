//! The windows for SSH keys.

use ferro_common::ask::{Look, MOVE_TO_TRASH, TRASH};
use ferro_common::home;
use ferro_common::shell::resolve_folder;
use ferro_core::Request;
use ferro_remote::{Authorized, Key, Keys, Zeroizing};

use super::App;
use super::servers::words;
use crate::dialog::Dialog;
use crate::sys;

type KeyCommand = fn(&mut App, Key);

const NOT_THE_SAME: &str = "The two passphrases are not the same.";

impl App {
    /// Lists the keys, with this one selected.
    pub(super) fn show_keys(&mut self, chosen: Option<&str>) {
        let keys = match self.keys.list() {
            Ok(keys) => keys,
            Err(e) => return self.show_error("The keys cannot be read", &e),
        };
        let text = match keys.is_empty() {
            true => {
                "With a key you can log in without a password. Create one, then allow it on a \
                 server."
            }
            false => "The keys in ~/.ssh. Only the public part may be given to others.",
        };
        let row = |key: &Key| {
            let mut remark = vec![key.kind.clone()];
            remark.push(match key.protected {
                Some(true) => "with passphrase".into(),
                Some(false) => "no passphrase".into(),
                None => "old format".into(),
            });
            if key.exposed {
                remark.push("others can read it".into());
            }
            if !key.comment.is_empty() {
                remark.push(key.comment.clone());
            }
            (key.name.clone(), remark.join("  ·  "))
        };
        let at = keys.iter().position(|key| Some(key.name.as_str()) == chosen).unwrap_or(0);
        let mut dialog = Dialog::new("SSH keys", text)
            .list(keys.iter().map(row).collect(), at)
            .close("Close", Look::Plain);
        if !keys.is_empty() {
            let calls: [(&str, KeyCommand); 4] = [
                ("Show", App::show_public),
                ("Allow", App::allow_key),
                ("Passphrase", App::change_passphrase),
                ("Trash", App::trash_key),
            ];
            for (name, call) in calls {
                let keys = keys.clone();
                dialog = dialog.button(name, Look::Plain, move |app, dialog| {
                    call(app, keys[dialog.chosen(0)].clone());
                });
            }
        }
        dialog = dialog.button("Import", Look::Plain, |app, _| app.import_key());
        self.show_dialog(dialog.button("New", Look::Main, |app, _| app.new_key()).start());
    }

    fn show_public(&mut self, key: Key) {
        let text = format!("{}\n\n{}", key.fingerprint, key.public.trim());
        let dialog = Dialog::new(&format!("Public key of {}", key.name), &text);
        let back = move |app: &mut App, _| app.show_keys(Some(&key.name));
        self.show_dialog(dialog.button("Back", Look::Main, back).start());
    }

    fn new_key(&mut self) {
        let text = "Ed25519, the kind that OpenSSH recommends. The passphrase protects the key if \
                    somebody copies the file. Without one, leave both fields empty.";
        let free = |name: &&str| !self.keys.folder().join(name).exists();
        let name = ["id_ed25519", "id_ferro"].into_iter().find(free).unwrap_or_default();
        let comment = format!("{}@{}", sys::read_user_name(), sys::read_host_name());
        let dialog = Dialog::new("New SSH key", text)
            .text("File name", name, "id_work")
            .text("Comment", &comment, "")
            .secret("Passphrase")
            .secret("Once more")
            .button("Cancel", Look::Plain, |app, _| app.show_keys(None))
            .button("Create", Look::Main, |app, dialog| {
                if dialog.value(2) != dialog.value(3) {
                    return app.show_form_again(dialog, NOT_THE_SAME);
                }
                let (name, comment) = (dialog.value(0).trim(), dialog.value(1).trim());
                match app.keys.create(name, comment, dialog.value(2)) {
                    Ok(key) => app.show_keys(Some(&key.name)),
                    Err(e) => app.show_form_again(dialog, &words(&e)),
                }
            });
        self.show_dialog(dialog.start());
    }

    fn import_key(&mut self) {
        let text = "The private key is copied into ~/.ssh. The original stays where it is.";
        let dialog = Dialog::new("Import a key", text)
            .text("File", "", "~/Downloads/id_work")
            .button("Cancel", Look::Plain, |app, _| app.show_keys(None))
            .button("Import", Look::Main, |app, dialog| {
                let here = app.active_panel().place.clone();
                let here = if !here.is_local() { home() } else { here.path };
                match app.keys.import(&resolve_folder(dialog.value(0).trim(), &here, &home())) {
                    Ok(key) => app.show_keys(Some(&key.name)),
                    Err(e) => app.show_form_again(dialog, &words(&e)),
                }
            });
        self.show_dialog(dialog.start());
    }

    fn change_passphrase(&mut self, key: Key) {
        let title = format!("Passphrase of {}", key.name);
        let name = key.name.clone();
        let back = move |app: &mut App, _| app.show_keys(Some(&name));
        let Some(protected) = key.protected else {
            let text = format!(
                "This key has an old format that Ferro can use, but not change. Convert it with \
                 this command:\n\nssh-keygen -p -f {}",
                sys::write_key_path(&key.path)
            );
            self.show_dialog(Dialog::new(&title, &text).button("Back", Look::Main, back).start());
            return;
        };
        let text = "Leave the new one empty to remove the protection. Nobody can restore a \
                    passphrase that you forget.";
        let mut dialog = Dialog::new(&title, text);
        if protected {
            dialog = dialog.secret("Old passphrase");
        }
        let first = usize::from(protected);
        let dialog = dialog
            .secret("New passphrase")
            .secret("Once more")
            .button("Cancel", Look::Plain, back)
            .button("Change", Look::Main, move |app, dialog| {
                let old = Zeroizing::new(if protected { dialog.value(0) } else { "" }.to_string());
                let new = dialog.value(first);
                if new != dialog.value(first + 1) {
                    return app.show_form_again(dialog, NOT_THE_SAME);
                }
                match Keys::change_passphrase(&key.path, &old, new) {
                    Ok(()) => app.show_keys(Some(&key.name)),
                    Err(e) => app.show_form_again(dialog, &words(&e)),
                }
            });
        self.show_dialog(dialog.start());
    }

    fn allow_key(&mut self, key: Key) {
        let open: Vec<_> = self.connections.iter().filter(|c| !c.is_lost()).cloned().collect();
        let title = format!("Allow {} on a server", key.name);
        let name = key.name.clone();
        let back = move |app: &mut App, _| app.show_keys(Some(&name));
        if open.is_empty() {
            let text = "Open a connection first, for example with your password. Then Ferro can \
                        add the public key there.";
            let dialog = Dialog::new(&title, text).button("Back", Look::Plain, back);
            let list = |app: &mut App, _| app.show_connections(false);
            self.show_dialog(dialog.button("Open connection", Look::Main, list).start());
            return;
        }
        let text = "The public key is added to ~/.ssh/authorized_keys of the user. Then everyone \
                    who has the private key can log in there.";
        let servers = open.iter().map(|c| (c.profile().name.clone(), c.profile().address()));
        let dialog = Dialog::new(&title, text)
            .list(servers.collect(), 0)
            .button("Cancel", Look::Plain, back)
            .button("Allow", Look::Main, move |app, dialog| {
                let (connection, key) = (open[dialog.chosen(0)].clone(), key.clone());
                let (server, name) = (connection.profile().name.clone(), key.name.clone());
                app.run_in_background(
                    move || connection.authorize_key(&key),
                    move |app, result| match result {
                        Ok(Authorized::Added) => {
                            app.show_note(&format!("{name} can now log in to {server}."));
                        }
                        Ok(Authorized::AlreadyThere) => {
                            app.show_note(&format!("{name} was already allowed on {server}."));
                        }
                        Err(e) => app.show_error("The key was not allowed", &e),
                    },
                );
            });
        self.show_dialog(dialog.start());
    }

    fn trash_key(&mut self, key: Key) {
        let title = format!("Move {} to {TRASH}?", key.name);
        let text = format!(
            "Servers that accept only this key will not let you in. The private key stays \
             readable in {} until you empty it.",
            if cfg!(windows) { TRASH } else { "the trash" }
        );
        let (files, name) = (key.files(), key.name);
        let dialog = Dialog::new(&title, &text)
            .button("Cancel", Look::Plain, move |app, _| app.show_keys(Some(&name)))
            .button(MOVE_TO_TRASH, Look::Danger, move |app, _| {
                app.plan_job(Request::Trash(files.clone()), files.clone());
            });
        self.show_dialog(dialog.start_safe());
    }
}
