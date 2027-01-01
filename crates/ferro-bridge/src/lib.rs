//! Gives other programs on this computer the files of the servers that Ferro has open: as a drive,
//! in VS Code, and to a browser or player. They all use the one SSH connection of Ferro.
//!
//! It listens only after one of these was asked for, only on this computer, and every address has
//! a secret part.
#![allow(missing_docs)]

mod dav;
mod editor;
mod http;
pub mod media;
mod note;
mod service;
mod sys;
mod view;
mod words;
mod zip;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ferro_remote::{Connection, Place};

use editor::Editor;
pub use editor::build_extension;
use service::Service;

/// A folder of a server that is a drive now.
#[derive(Debug, Clone)]
pub struct Drive {
    /// Where its files are.
    pub place: PathBuf,
    /// The server and the folder, for people.
    pub name: String,
    share: String,
    address: String,
    mount: sys::Mount,
}

/// What happened after a folder was given to VS Code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opened {
    Yes,
    /// The person has to allow the extension first.
    NeedsExtension,
}

#[derive(Default)]
struct State {
    service: Option<Arc<Service>>,
    drives: Vec<Drive>,
    /// The address of each server that VS Code can open, and its share.
    servers: Vec<(String, String)>,
}

/// Everything that other programs get from this Ferro. An error is a text for the person.
pub struct Sharing {
    folder: PathBuf,
    state: Mutex<State>,
}

impl Sharing {
    /// Nothing happens before something is shared. `folder` is the one for the state of Ferro.
    pub fn new(folder: &Path) -> Arc<Self> {
        Arc::new(Self { folder: folder.join("bridge"), state: Mutex::default() })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn start(&self, state: &mut State) -> Result<Arc<Service>, String> {
        if let Some(service) = &state.service {
            return Ok(Arc::clone(service));
        }
        let started = sys::make_private_folder(&self.folder).and_then(|()| {
            note::remove_old(&self.folder);
            Service::start(&self.folder)
        });
        let service = started.map_err(|e| format!("Ferro cannot share files: {e}"))?;
        state.service = Some(Arc::clone(&service));
        Ok(service)
    }

    /// Lets the extension for VS Code open this server.
    pub fn share_server(&self, server: &Arc<Connection>) -> Result<(), String> {
        let mut state = self.lock();
        let service = self.start(&mut state)?;
        let address = server.profile().address();
        let root = Connection::read_path("/").map_err(|e| e.to_string())?;
        let share = service.add_share(&address, server, &root);
        if state.servers.iter().all(|(known, _)| *known != address) {
            state.servers.push((address, share));
        }
        note::write(&service, &state.servers).map_err(|e| format!("VS Code cannot be told: {e}"))
    }

    /// Opens a folder in VS Code. For a server it needs the extension of Ferro, which is installed
    /// only if `may_install` says so. This takes a moment.
    pub fn open_in_vscode(&self, folder: &Place, may_install: bool) -> Result<Opened, String> {
        let editor = Editor::find()?;
        let Some(server) = &folder.server else {
            return editor.open_local(&folder.path).map(|()| Opened::Yes);
        };
        if !editor.is_ready(self)? {
            if !may_install {
                return Ok(Opened::NeedsExtension);
            }
            editor.install(self)?;
        }
        self.share_server(server)?;
        editor.open(server, &folder.path).map(|()| Opened::Yes)
    }

    /// The address where a browser or player can read this file, and nothing else.
    pub fn show_file(&self, server: &Arc<Connection>, path: &Path) -> Result<String, String> {
        let service = self.start(&mut self.lock())?;
        service.add_view(server, path).map_err(|e| format!("The file cannot be shown: {e}"))
    }

    /// Makes a drive of a folder. This takes a moment.
    pub fn map_drive(&self, server: &Arc<Connection>, folder: &Path) -> Result<Drive, String> {
        let profile = server.profile();
        let shown = Connection::write_path(folder).ok_or("This folder has unknown characters.")?;
        let service = self.start(&mut self.lock())?;
        let wish = match folder.file_name().and_then(|name| name.to_str()) {
            Some(name) => format!("{}-{name}", profile.host),
            None => profile.host.clone(),
        };
        let share = service.add_share(&wish, server, folder);
        if let Some(drive) = self.list_drives().into_iter().find(|drive| drive.share == share) {
            return Ok(drive);
        }
        // Meanwhile the system already asks for files.
        let mount =
            sys::mount(service.port, &service.write_base(&share), &share).map_err(|reason| {
                self.remove_unused_share(&service, &share);
                format!("The drive was not made. {reason}")
            })?;
        let drive = Drive {
            place: mount.place.clone(),
            name: format!("{}:{shown}", profile.address()),
            share,
            address: profile.address(),
            mount,
        };
        self.lock().drives.push(drive.clone());
        Ok(drive)
    }

    pub fn list_drives(&self) -> Vec<Drive> {
        self.lock().drives.clone()
    }

    /// Takes every drive away. Files that were saved stay on their server.
    pub fn unmap_drives(&self) -> Result<(), String> {
        let drives = std::mem::take(&mut self.lock().drives);
        self.unmap(drives)
    }

    fn unmap(&self, drives: Vec<Drive>) -> Result<(), String> {
        let service = self.lock().service.clone();
        let mut result = Ok(());
        for drive in drives {
            if let Err(reason) = sys::unmount(&drive.mount) {
                let place = drive.place.display();
                result = Err(format!("The system still uses {place}: {reason}"));
            }
            if let Some(service) = &service {
                self.remove_unused_share(service, &drive.share);
            }
        }
        result
    }

    /// VS Code and a drive can use the same share.
    fn remove_unused_share(&self, service: &Service, share: &str) {
        let state = self.lock();
        let is_used = state.drives.iter().any(|drive| drive.share == share)
            || state.servers.iter().any(|(_, used)| used == share);
        if !is_used {
            service.remove_share(share);
        }
    }

    /// Uses a new connection in place of a lost one. Drives and VS Code go on with it.
    pub fn renew(&self, server: &Arc<Connection>) {
        if let Some(service) = &self.lock().service {
            service.renew(server);
        }
    }

    /// Stops sharing a server that the person closes.
    pub fn forget(&self, server: &Connection) {
        let address = server.profile().address();
        let drives = {
            let mut state = self.lock();
            let of_server = state.drives.extract_if(.., |drive| drive.address == address);
            of_server.collect::<Vec<_>>()
        };
        let _ = self.unmap(drives);
        let mut state = self.lock();
        state.servers.retain(|(known, _)| *known != address);
        if let Some(service) = &state.service {
            service.remove(server);
            let _ = note::write(service, &state.servers);
        }
    }

    /// Takes everything back. Ferro does this when it ends.
    pub fn close(&self) {
        let _ = self.unmap_drives();
        let mut state = self.lock();
        state.servers.clear();
        if let Some(service) = state.service.take() {
            service.close();
            let _ = std::fs::remove_file(note::find_path(&self.folder));
        }
    }
}

impl Drop for Sharing {
    fn drop(&mut self) {
        self.close();
    }
}
