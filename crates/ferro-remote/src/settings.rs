//! Saved connections. Passwords and passphrases are never part of them.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::files;

/// How to prove who you are.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Login {
    /// Any key that the running SSH agent offers.
    #[default]
    Agent,
    /// One private key file.
    Key(PathBuf),
    /// A password, which is asked for each time.
    Password,
}

/// One saved connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    /// The name for people. It is unique.
    pub name: String,
    /// The host name or address.
    pub host: String,
    /// The port, normally 22.
    pub port: u16,
    /// The user on the server.
    pub user: String,
    /// The folder to open first. Empty means the home folder on the server.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
    /// How to log in.
    pub login: Login,
}

impl Profile {
    /// Checks every field.
    pub fn check(&self) -> Result<(), Error> {
        let odd = |c: char| c.is_whitespace() || c.is_control();
        let fail = |text: &str| Err(Error::Invalid(text.into()));
        if self.name.trim().is_empty() || self.name.contains(char::is_control) {
            return fail("Give the connection a name.");
        }
        // The other characters have a meaning in the known_hosts file.
        let bad = |c: char| odd(c) || "*?!,|[]/@#".contains(c);
        if self.host.is_empty() || self.host.starts_with('-') || self.host.contains(bad) {
            return fail("Enter a host name or an address, without a user or a port.");
        }
        if self.port == 0 {
            return fail("The port must be between 1 and 65535.");
        }
        if self.user.is_empty() || self.user.contains(odd) {
            return fail("Enter the user name on the server.");
        }
        if !self.folder.is_empty() && !self.folder.starts_with('/') {
            return fail("The first folder must start with a slash.");
        }
        match &self.login {
            Login::Key(path) if !path.is_absolute() => fail("Choose a key."),
            _ => Ok(()),
        }
    }

    /// Reads `user@host:port/folder`. Only the host is needed. The address becomes the name.
    pub fn from_address(text: &str, user: &str, login: Login) -> Result<Self, Error> {
        let text = text.trim();
        let text = ["ssh://", "sftp://", "sh://"]
            .iter()
            .find_map(|start| text.strip_prefix(start))
            .unwrap_or(text);
        let (server, folder) = match text.find('/') {
            Some(slash) => text.split_at(slash),
            None => (text, ""),
        };
        let (user, server) = server.rsplit_once('@').unwrap_or((user, server));
        let (host, port) = match server.split_once(':') {
            // More than one colon belongs to an IPv6 address.
            Some((host, port)) if !port.contains(':') => {
                // The port 0 is refused below.
                (host, if port.is_empty() { 22 } else { port.parse().unwrap_or(0) })
            }
            _ => (server, 22),
        };
        let mut profile = Self {
            name: String::new(),
            host: host.into(),
            port,
            user: user.into(),
            folder: folder.into(),
            login,
        };
        profile.name = profile.address();
        profile.check()?;
        Ok(profile)
    }

    /// The address for people: `anna@example.org`, with the port if it is unusual.
    pub fn address(&self) -> String {
        match self.port {
            22 => format!("{}@{}", self.user, self.host),
            port => format!("{}@{}:{port}", self.user, self.host),
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Content {
    #[serde(default)]
    connection: Vec<Profile>,
}

/// The settings file.
#[derive(Debug, Clone)]
pub struct Settings {
    path: PathBuf,
}

impl Settings {
    /// Uses `connections.toml` in this folder.
    pub fn new(folder: &Path) -> Self {
        Self { path: folder.join("connections.toml") }
    }

    /// A saved connection by its name, or else by its address.
    pub fn find(&self, text: &str) -> Result<Option<Profile>, Error> {
        let mut profiles = self.load()?;
        let found = profiles.iter().position(|profile| profile.name == text);
        let found = found.or_else(|| profiles.iter().position(|profile| profile.address() == text));
        Ok(found.map(|index| profiles.swap_remove(index)))
    }

    /// The saved connections, sorted by name.
    pub fn load(&self) -> Result<Vec<Profile>, Error> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(Error::from_file_error(&self.path, e)),
        };
        let mut content: Content =
            toml::from_str(&text).map_err(|e| Error::from_file_error(&self.path, e.message()))?;
        content.connection.sort_by_key(|profile| profile.name.to_lowercase());
        Ok(content.connection)
    }

    /// Saves a connection. `old` is the name it had before, or `None` for a new one.
    pub fn save(&self, old: Option<&str>, profile: Profile) -> Result<(), Error> {
        profile.check()?;
        // A file that cannot be read is reported here and never overwritten.
        let mut all = self.load()?;
        all.retain(|other| Some(other.name.as_str()) != old);
        if all.iter().any(|other| other.name == profile.name) {
            return Err(Error::Exists(format!("a connection named {}", profile.name)));
        }
        all.push(profile);
        self.write(all)
    }

    /// Forgets a connection.
    pub fn remove(&self, name: &str) -> Result<(), Error> {
        let mut all = self.load()?;
        all.retain(|other| other.name != name);
        self.write(all)
    }

    fn write(&self, connection: Vec<Profile>) -> Result<(), Error> {
        let text = toml::to_string_pretty(&Content { connection })
            .map_err(|e| Error::from_file_error(&self.path, e))?;
        files::create_private_folder(self.path.parent().unwrap_or(Path::new("/")))?;
        files::replace_file(&self.path, text.as_bytes(), 0o600)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Scenario: Short and long addresses
    #[test]
    fn addresses() {
        let read = |text: &str| Profile::from_address(text, "anna", Login::Password);
        let parts = |text: &str| {
            let profile = read(text).unwrap();
            (profile.user, profile.host, profile.port, profile.folder)
        };
        let expected = |user: &str, host: &str, port, folder: &str| {
            (user.to_string(), host.to_string(), port, folder.to_string())
        };
        assert_eq!(parts("example.org"), expected("anna", "example.org", 22, ""));
        assert_eq!(
            parts(" sh://scm@192.0.2.7:2222/home/scm "),
            expected("scm", "192.0.2.7", 2222, "/home/scm")
        );
        assert_eq!(parts("bob@host:/srv/a@b:1"), expected("bob", "host", 22, "/srv/a@b:1"));
        assert_eq!(parts("2001:db8::7"), expected("anna", "2001:db8::7", 22, ""));
        assert_eq!(read("bob@host:2222").unwrap().name, "bob@host:2222");
        for wrong in ["", "@", "bob@", "host:x", "host:0", "host:99999", "-host", "a b"] {
            assert!(read(wrong).is_err(), "{wrong}");
        }
    }
}
