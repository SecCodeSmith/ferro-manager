//! Files of servers for other programs: drives, VS Code, browsers and players.

use ferro_bridge::{Opened, Sharing, media};

use super::folders::NO_VIEWER;
use super::*;

impl App {
    /// Without this nothing is shared. With `all` VS Code can use every server that is opened.
    pub fn share_through(&mut self, sharing: Arc<Sharing>, all: bool) {
        self.sharing = Some(sharing);
        self.shares_servers = all;
    }

    /// Whether the person switched sharing on, in the settings or for this start. Tells if not.
    fn may_share(&mut self) -> bool {
        let may = self.options.share_servers || self.shares_servers;
        if !may {
            self.show_note(ask::SHARING_IS_OFF);
        }
        may
    }

    /// Takes everything back from the other programs.
    pub(super) fn end_sharing(&mut self) {
        self.shares_servers = false;
        if let Some(sharing) = self.sharing.clone() {
            self.run_in_background(move || sharing.close(), |_, ()| {});
        }
    }

    /// Runs slow work with the sharing behind a dialog.
    fn share<T: Send + 'static>(
        &mut self,
        title: &str,
        work: impl FnOnce(&Sharing) -> Result<T, String> + Send + 'static,
        then: impl FnOnce(&mut App, T) + Send + 'static,
    ) {
        let Some(sharing) = self.sharing.clone() else { return };
        self.wait_for(
            title,
            move || work(&sharing),
            move |app, result| match result {
                Ok(result) => then(app, result),
                Err(reason) => app.show_note(&reason),
            },
        );
    }

    /// Goes on with a new connection where a lost one was used.
    pub(super) fn share_connection(&mut self, connection: &Arc<Connection>) {
        let Some(sharing) = &self.sharing else { return };
        sharing.renew(connection);
        if self.shares_servers
            && let Err(reason) = sharing.share_server(connection)
        {
            self.show_note(&reason);
        }
    }

    pub(super) fn stop_sharing(&mut self, connection: &Arc<Connection>) {
        if let Some(sharing) = self.sharing.clone() {
            let connection = Arc::clone(connection);
            // The system can need a while to let a drive go.
            self.run_in_background(move || sharing.forget(&connection), |_, ()| {});
        }
    }

    /// The folder of a server in the active panel, or else in the other one.
    fn find_server_folder(&mut self) -> Option<Place> {
        let places = [self.active, 1 - self.active].map(|index| self.panels[index].place.clone());
        let found = places.into_iter().find(|place| !place.is_local());
        if found.is_none() {
            self.show_note(ask::ONLY_ON_SERVER);
        }
        found
    }

    pub(super) fn open_in_vscode(&mut self, may_install: bool) {
        let folder = self.active_panel().place.clone();
        if !folder.is_local() && !self.may_share() {
            return;
        }
        self.share(
            "Opening VS Code",
            move |sharing| sharing.open_in_vscode(&folder, may_install),
            |app, opened| match opened {
                Opened::Yes => app.show_note(ask::OPENED_IN_EDITOR),
                Opened::NeedsExtension => {
                    let dialog = Dialog::new("Add Ferro to VS Code?", ask::NEEDS_EXTENSION)
                        .close("Cancel", Look::Plain)
                        .button("Add and open", Look::Main, |app, _| app.open_in_vscode(true));
                    app.show_dialog(dialog.start());
                }
            },
        );
    }

    pub(super) fn map_drive(&mut self) {
        if !self.may_share() {
            return;
        }
        let Some(Place { server: Some(server), path }) = self.find_server_folder() else { return };
        self.share(
            "Mapping the folder",
            move |sharing| sharing.map_drive(&server, &path),
            |app, drive| {
                let place = drive.place.display().to_string();
                let facts = [("Folder".to_string(), drive.name), ("Drive".to_string(), place)];
                let dialog = Dialog::new("The folder is mapped", ask::DRIVE_TEXT);
                let dialog = dialog.facts(facts.into_iter()).close("Close", Look::Main);
                app.show_dialog(dialog.start_main());
            },
        );
    }

    pub(super) fn unmap_drives(&mut self) {
        if self.sharing.as_ref().is_none_or(|sharing| sharing.list_drives().is_empty()) {
            return self.show_note(ask::NO_DRIVES);
        }
        self.share("Unmapping", Sharing::unmap_drives, |app, ()| app.show_note(ask::DRIVES_GONE));
    }

    /// Shows a text in the terminal, and pictures, videos and sounds with the desktop.
    pub(super) fn view_file(&mut self) {
        let panel = self.active_panel();
        let (place, selected) = (panel.place.clone(), panel.selected());
        match text::choose_one(selected) {
            Ok(path) if media::find_kind(&path).is_some() => self.show_media(place.with_path(path)),
            _ => self.show_file(text::find_viewer(), NO_VIEWER),
        }
    }

    pub(super) fn show_media(&mut self, file: Place) {
        if !sys::has_desktop() {
            return self.show_note(ask::NEEDS_DESKTOP);
        }
        let Some(server) = file.server else { return self.open_with_desktop(&file.path) };
        if !self.may_share() {
            return;
        }
        let shown = self.sharing.as_ref().map(|sharing| sharing.show_file(&server, &file.path));
        match shown {
            Some(Ok(address)) => self.open_address(address, format::name(&file.path)),
            Some(Err(reason)) => self.show_note(&reason),
            None => {}
        }
    }
}
