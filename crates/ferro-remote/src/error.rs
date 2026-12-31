//! Errors of connections, keys and settings.

use std::path::PathBuf;

/// Why a connection, a key or the settings cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// A value in a form cannot be used.
    #[error("{0}")]
    Invalid(String),
    /// The server cannot be reached.
    #[error("{host} cannot be reached: {reason}")]
    Unreachable {
        /// The server.
        host: String,
        /// What went wrong.
        reason: String,
    },
    /// The host key is not trusted, so nothing was sent.
    #[error("the host key of this server is not trusted")]
    NotTrusted,
    /// The server did not accept the login.
    #[error("the server did not accept the login: {0}")]
    Refused(String),
    /// The passphrase does not open the key.
    #[error("the passphrase is wrong")]
    Passphrase,
    /// The key file has another format.
    #[error(
        "{}: this key format is not supported. Convert it with: ssh-keygen -p -f FILE",
        .0.display()
    )]
    KeyFormat(PathBuf),
    /// The name is in use.
    #[error("{0} already exists")]
    Exists(String),
    /// A local file cannot be used.
    #[error("{}: {reason}", .path.display())]
    File {
        /// The file.
        path: PathBuf,
        /// What went wrong.
        reason: String,
    },
    /// The server reported an error.
    #[error("the server reported: {0}")]
    Server(String),
    /// The connection does not work any more.
    #[error("the connection was lost")]
    Lost,
}

impl Error {
    pub(crate) fn from_file_error(path: impl Into<PathBuf>, reason: impl ToString) -> Self {
        Self::File { path: path.into(), reason: reason.to_string() }
    }
}
