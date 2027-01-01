//! Files of servers for other programs: drives, VS Code, browsers and players. And pictures.

use std::io::Read;

use ferro_bridge::Opened;

use super::*;

/// Larger pictures are left to the browser.
const LARGEST_PICTURE: u64 = 64 << 20;

fn read_picture(file: &Place) -> Option<glib::Bytes> {
    let most = LARGEST_PICTURE + 1;
    let bytes = match &file.server {
        Some(server) => server.read_beginning(&file.path, most).ok()?,
        None => {
            let mut bytes = Vec::new();
            std::fs::File::open(&file.path).ok()?.take(most).read_to_end(&mut bytes).ok()?;
            bytes
        }
    };
    (bytes.len() < most as usize).then(|| glib::Bytes::from_owned(bytes))
}

impl App {
    /// Whether the person switched sharing on, in the settings or for this start. Tells if not.
    fn may_share(self: &Rc<Self>) -> bool {
        let may = self.options.borrow().share_servers || self.shares_servers.get();
        if !may {
            self.show_note(ask::SHARING_IS_OFF, None);
        }
        may
    }

    /// Takes everything back from the other programs.
    pub(super) fn end_sharing(&self) {
        self.shares_servers.set(false);
        let sharing = Arc::clone(&self.sharing);
        std::thread::spawn(move || sharing.close());
    }

    /// Runs slow work with the sharing behind a window, and returns what it made.
    async fn share<T: Send + 'static>(
        self: &Rc<Self>,
        title: &str,
        work: impl FnOnce(&Sharing) -> Result<T, String> + Send + 'static,
    ) -> Option<T> {
        let sharing = Arc::clone(&self.sharing);
        match self.wait_for(title, move || Ok(work(&sharing))).await? {
            Ok(Ok(result)) => return Some(result),
            Ok(Err(reason)) => self.show_note(&reason, None),
            Err(e) => self.show_note(&e.to_string(), None),
        }
        None
    }

    /// Goes on with a new connection where a lost one was used.
    pub(super) fn share_connection(self: &Rc<Self>, connection: &Arc<Connection>) {
        self.sharing.renew(connection);
        if self.shares_servers.get()
            && let Err(reason) = self.sharing.share_server(connection)
        {
            self.show_note(&reason, None);
        }
    }

    pub(super) fn stop_sharing(&self, connection: &Arc<Connection>) {
        let (sharing, connection) = (Arc::clone(&self.sharing), Arc::clone(connection));
        // The system can need a while to let a drive go.
        std::thread::spawn(move || sharing.forget(&connection));
    }

    pub(super) fn open_in_vscode(self: &Rc<Self>, may_install: bool) {
        let (app, folder) = (Rc::clone(self), self.active_panel().place());
        if !folder.is_local() && !self.may_share() {
            return;
        }
        glib::spawn_future_local(async move {
            let open = move |sharing: &Sharing| sharing.open_in_vscode(&folder, may_install);
            match app.share("Opening VS Code", open).await {
                Some(Opened::Yes) => app.show_note(ask::OPENED_IN_EDITOR, None),
                Some(Opened::NeedsExtension) => app.ask_for_extension(),
                None => {}
            }
        });
    }

    fn ask_for_extension(self: &Rc<Self>) {
        let mut sheet = Sheet::new("Add Ferro to VS Code?", ask::NEEDS_EXTENSION);
        sheet.button(&self.sheets, "Cancel", Look::Plain, || {});
        let add = weak_call(self, |app| app.open_in_vscode(true));
        sheet.button(&self.sheets, "Add and open", Look::Main, add);
        self.sheets.show(sheet);
    }

    pub(super) fn map_drive(self: &Rc<Self>) {
        if !self.may_share() {
            return;
        }
        let places = [self.active_panel(), self.other_panel()].map(|panel| panel.place());
        let found = places.into_iter().find(|place| !place.is_local());
        let Some(Place { server: Some(server), path }) = found else {
            return self.show_note(ask::ONLY_ON_SERVER, None);
        };
        let app = Rc::clone(self);
        glib::spawn_future_local(async move {
            let map = move |sharing: &Sharing| sharing.map_drive(&server, &path);
            if let Some(drive) = app.share("Mapping the folder", map).await {
                app.show_drive(&drive);
            }
        });
    }

    fn show_drive(self: &Rc<Self>, drive: &ferro_bridge::Drive) {
        let mut sheet = Sheet::new("The folder is mapped", ask::DRIVE_TEXT);
        sheet.add(&paragraph(&drive.name));
        sheet.add(&paragraph(&drive.place.to_string_lossy()));
        let place = drive.place.clone();
        let show = weak_call(self, move |app| {
            app.active_panel().open_place(Place::local(&place));
        });
        sheet.button(&self.sheets, "Show in panel", Look::Plain, show);
        sheet.button(&self.sheets, "Close", Look::Main, || {});
        self.sheets.show(sheet);
    }

    pub(super) fn unmap_drives(self: &Rc<Self>) {
        if self.sharing.list_drives().is_empty() {
            return self.show_note(ask::NO_DRIVES, None);
        }
        let app = Rc::clone(self);
        glib::spawn_future_local(async move {
            if app.share("Unmapping", Sharing::unmap_drives).await.is_some() {
                app.show_note(ask::DRIVES_GONE, None);
            }
        });
    }

    // ----- Pictures, videos and sounds -----

    /// Shows a picture here, and everything else in the program for it.
    pub(super) fn show_media(self: &Rc<Self>, file: Place, kind: media::Kind) {
        if kind != media::Kind::Picture {
            return self.show_outside(&file);
        }
        let app = Rc::clone(self);
        glib::spawn_future_local(async move {
            let title = format!("Getting {}", format::name(&file.path));
            let used = file.clone();
            let read = move || {
                let bytes = read_picture(&used);
                Ok(bytes.and_then(|bytes| gdk::Texture::from_bytes(&bytes).ok()))
            };
            match app.wait_for(&title, read).await {
                Some(Ok(Some(picture))) => app.show_picture(file, &picture),
                // Another program may know more kinds of pictures.
                Some(_) => app.show_outside(&file),
                None => {}
            }
        });
    }

    fn show_picture(self: &Rc<Self>, file: Place, picture: &gdk::Texture) {
        let (width, height) = (picture.width(), picture.height());
        let mut sheet =
            Sheet::new(&format::name(&file.path), &format!("{width} × {height} pixels"));
        // As large as the window allows, and never larger than it is.
        let room = |size: i32, border: i32| (size - border).max(160);
        let (most_wide, most_high) =
            (room(self.window.width(), 160), room(self.window.height(), 260));
        let share = (f64::from(most_wide) / f64::from(width))
            .min(f64::from(most_high) / f64::from(height))
            .min(1.0);
        let scale = |size: i32| ((f64::from(size) * share) as i32).max(1);
        let shown = gtk::Picture::for_paintable(picture);
        shown.set_size_request(scale(width), scale(height));
        shown.set_halign(gtk::Align::Center);
        shown.set_can_shrink(true);
        sheet.add(&shown);
        sheet.button(&self.sheets, "Close", Look::Main, || {});
        let outside = weak_call(self, move |app| app.show_outside(&file));
        sheet.button(&self.sheets, "Open outside", Look::Plain, outside);
        self.sheets.show(sheet);
    }

    /// Opens a file with the program of the system. One of a server is read while it is shown.
    fn show_outside(self: &Rc<Self>, file: &Place) {
        let name = format::name(&file.path);
        let app = Rc::clone(self);
        let tell = move |result: Result<(), glib::Error>| {
            if result.is_err() {
                app.show_note(&format!("No program could open {name}."), None);
            }
        };
        let window = Some(&self.window);
        let Some(server) = &file.server else {
            let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(&file.path)));
            return launcher.launch(window, gio::Cancellable::NONE, tell);
        };
        if !self.may_share() {
            return;
        }
        match self.sharing.show_file(server, &file.path) {
            Ok(address) => {
                gtk::UriLauncher::new(&address).launch(window, gio::Cancellable::NONE, tell);
            }
            Err(reason) => self.show_note(&reason, None),
        }
    }
}
