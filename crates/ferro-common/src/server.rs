//! Renaming, viewing and editing on a server: what both apps share.

use std::path::PathBuf;
use std::sync::Arc;

use ferro_core::{Error, Request};
use ferro_remote::{Connection, SaveError, WorkingCopy};

use crate::format;

/// Renames an item or creates a folder on a server. Returns the new path, and what was done.
pub fn change_names(
    server: &Arc<Connection>,
    request: &Request,
) -> Result<(PathBuf, String), Error> {
    let place = &server.profile().name;
    match request {
        Request::Rename { source, name } => {
            let path = server.rename_item(source, name)?;
            let (old, new) = (format::name(source), format::name(&path));
            Ok((path, format!("Renamed {old} to {new} on {place}.")))
        }
        Request::NewFolder { parent, name } => {
            let path = server.create_folder(parent, name)?;
            let text = format!("Created the folder {} on {place}.", format::name(&path));
            Ok((path, text))
        }
        // The other requests are jobs on this computer.
        _ => Err(Error::NoSuchJob),
    }
}

/// How an edited file goes back to its server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saving {
    /// Only if nobody else changed the file there.
    IfUnchanged,
    Replace,
    OtherName,
}

impl Saving {
    pub fn run(self, copy: &mut WorkingCopy) -> Result<(), SaveError> {
        match self {
            Self::IfUnchanged => copy.save(false),
            Self::Replace => copy.save(true),
            Self::OtherName => copy.save_as_other(),
        }
    }
}

/// The name of an edited file on the server.
pub fn file_name(copy: &WorkingCopy) -> String {
    format::name(copy.server_path())
}

pub fn describe_saved(copy: &WorkingCopy) -> String {
    format!("Saved {} on {}.", file_name(copy), copy.server().profile().name)
}

/// Where the changes are if they did not reach the server.
pub fn describe_kept(copy: &WorkingCopy) -> String {
    format!("Your version is in {}.", format::folder(copy.local_path()))
}

/// The title and the text for a file that did not reach the server.
pub fn describe_problem(copy: &WorkingCopy, error: &SaveError) -> (String, String) {
    let (name, kept) = (file_name(copy), describe_kept(copy));
    let server = &copy.server().profile().name;
    match error {
        SaveError::ServerChanged => (
            format!("{name} was changed on {server} meanwhile"),
            format!("Somebody else changed or removed it while you had it open. {kept}"),
        ),
        _ if copy.server().is_lost() => (
            format!("{name} was not saved on {server}"),
            format!("The connection was lost. Connect again, and Ferro saves it. {kept}"),
        ),
        other => {
            let reason = format::sentence(&other.to_string());
            (format!("{name} was not saved on {server}"), format!("{reason} {kept}"))
        }
    }
}
