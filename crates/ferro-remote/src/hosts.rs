//! Host keys: is this the server it claims to be?

use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use hmac::{Hmac, KeyInit, Mac};
use ssh_key::known_hosts::{HostPatterns, KnownHosts, Marker};
use ssh_key::public::KeyData;
use ssh_key::{HashAlg, PublicKey};

use crate::error::Error;
use crate::files;

/// What is known about a host key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trust {
    /// It is the known key.
    Known,
    /// This server was never used before.
    New,
    /// Another key is known for this server. Somebody may be pretending to be it.
    Changed {
        /// The file with the known key.
        file: PathBuf,
    },
    /// The key is marked as stolen or no longer valid.
    Revoked,
}

/// The known keys of one server.
pub(crate) struct Known {
    keys: Vec<(KeyData, PathBuf)>,
    revoked: Vec<KeyData>,
    write_to: PathBuf,
    host: String,
}

/// The name in `known_hosts`.
fn format_host_name(host: &str, port: u16) -> String {
    let host = host.to_lowercase();
    if port == 22 { host } else { format!("[{host}]:{port}") }
}

/// Compares with `*` for any text and `?` for one character.
fn matches(pattern: &[u8], text: &[u8]) -> bool {
    match (pattern.first(), text.first()) {
        (None, None) => true,
        (Some(b'*'), _) => {
            matches(&pattern[1..], text) || (!text.is_empty() && matches(pattern, &text[1..]))
        }
        (Some(b'?'), Some(_)) => matches(&pattern[1..], &text[1..]),
        (Some(a), Some(b)) if a.eq_ignore_ascii_case(b) => matches(&pattern[1..], &text[1..]),
        _ => false,
    }
}

fn applies(patterns: &HostPatterns, host: &str) -> bool {
    match patterns {
        HostPatterns::Patterns(patterns) => {
            let hit = |pattern: &str| matches(pattern.as_bytes(), host.as_bytes());
            !patterns.iter().filter_map(|p| p.strip_prefix('!')).any(hit)
                && patterns.iter().any(|pattern| hit(pattern))
        }
        HostPatterns::HashedName { salt, hash } => {
            let Ok(mut mac) = Hmac::<sha1::Sha1>::new_from_slice(salt) else { return false };
            mac.update(host.as_bytes());
            mac.verify_slice(hash).is_ok()
        }
    }
}

impl Known {
    pub(crate) fn read(ssh: &Path, host: &str, port: u16) -> Result<Self, Error> {
        let own = ssh.join("known_hosts");
        let host = format_host_name(host, port);
        let mut known = Self { keys: Vec::new(), revoked: Vec::new(), write_to: own.clone(), host };
        for file in [own, "/etc/ssh/ssh_known_hosts".into()] {
            let text = match std::fs::read(&file) {
                Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                // Without this file a changed key would look like a new one.
                Err(e) => return Err(Error::from_file_error(file, e)),
            };
            for entry in KnownHosts::new(&text).flatten() {
                if !applies(entry.host_patterns(), &known.host) {
                    continue;
                }
                let key = entry.public_key().key_data().clone();
                match entry.marker() {
                    None => known.keys.push((key, file.clone())),
                    Some(Marker::Revoked) => known.revoked.push(key),
                    Some(Marker::CertAuthority) => {}
                }
            }
        }
        Ok(known)
    }

    /// The host key types to ask for, with the known ones first. Otherwise a server with several
    /// keys could answer with another one, which would look like a changed key.
    pub(crate) fn preference(&self) -> String {
        const ALL: [(&str, &str); 5] = [
            ("ssh-ed25519", "ssh-ed25519"),
            ("ecdsa-sha2-nistp256", "ecdsa-sha2-nistp256"),
            ("ecdsa-sha2-nistp384", "ecdsa-sha2-nistp384"),
            ("ecdsa-sha2-nistp521", "ecdsa-sha2-nistp521"),
            ("ssh-rsa", "rsa-sha2-512,rsa-sha2-256"),
        ];
        let known = |kind: &str| self.keys.iter().any(|(key, _)| key.algorithm().as_str() == kind);
        let (first, rest): (Vec<_>, Vec<_>) = ALL.iter().partition(|(kind, _)| known(kind));
        first.iter().chain(&rest).map(|(_, names)| *names).collect::<Vec<_>>().join(",")
    }

    pub(crate) fn check_host_key(&self, key: &PublicKey) -> Trust {
        let data = key.key_data();
        if self.revoked.contains(data) {
            return Trust::Revoked;
        }
        match self.keys.first() {
            _ if self.keys.iter().any(|(known, _)| known == data) => Trust::Known,
            Some((_, file)) => Trust::Changed { file: file.clone() },
            None => Trust::New,
        }
    }

    /// Adds a key at the end of the user's `known_hosts`.
    pub(crate) fn add_host_key(&self, key: &PublicKey) -> Result<(), Error> {
        let path = &self.write_to;
        files::create_private_folder(path.parent().unwrap_or(Path::new("/")))?;
        let line = PublicKey::new(key.key_data().clone(), "")
            .to_openssh()
            .map_err(|e| Error::from_file_error(path, e))?;
        let write = || {
            let mut options = OpenOptions::new();
            let mut file = options.read(true).append(true).create(true).mode(0o600).open(path)?;
            let mut text = format!("{} {}\n", self.host, line.trim());
            if file.seek(SeekFrom::End(0))? > 0 {
                file.seek(SeekFrom::End(-1))?;
                let mut last = [0];
                file.read_exact(&mut last)?;
                if last != *b"\n" {
                    text.insert(0, '\n');
                }
            }
            file.write_all(text.as_bytes())?;
            file.sync_all()
        };
        write().map_err(|e: std::io::Error| Error::from_file_error(path, e))
    }
}

/// `SHA256:…`, as `ssh-keygen -l` shows it.
pub(crate) fn fingerprint(key: &PublicKey) -> String {
    key.fingerprint(HashAlg::Sha256).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        assert!(matches(b"*.example.org", b"a.example.org"));
        assert!(!matches(b"*.example.org", b"example.org"));
        assert!(matches(b"10.0.0.?", b"10.0.0.7"));
        assert!(!matches(b"10.0.0.?", b"10.0.0.17"));
        let list = |text: &str| HostPatterns::Patterns(text.split(',').map(Into::into).collect());
        assert!(applies(&list("*.org,!bad.org"), "good.org"));
        assert!(!applies(&list("*.org,!bad.org"), "bad.org"));
        assert_eq!(format_host_name("Example.org", 22), "example.org");
        assert_eq!(format_host_name("example.org", 2222), "[example.org]:2222");
    }
}
