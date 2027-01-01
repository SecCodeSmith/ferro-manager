//! SSH keys in `~/.ssh`.

use std::path::{Path, PathBuf};

use getrandom::SysRng;
use ssh_key::private::Ed25519Keypair;
use ssh_key::{Algorithm, HashAlg, LineEnding, PrivateKey, PublicKey};
use zeroize::Zeroizing;

use crate::error::Error;
use crate::{files, sys};

/// One key pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    /// The file name of the private key.
    pub name: String,
    /// The private key.
    pub path: PathBuf,
    /// The kind for people, such as `Ed25519`.
    pub kind: String,
    /// `SHA256:…`
    pub fingerprint: String,
    /// The comment, often an address.
    pub comment: String,
    /// The line for `authorized_keys`.
    pub public: String,
    /// Whether a passphrase protects the file. `None` for old formats that Ferro cannot read.
    pub protected: Option<bool>,
    /// Other users of this computer can read the file.
    pub exposed: bool,
}

impl Key {
    /// Both files of the pair, as far as they exist.
    pub fn files(&self) -> Vec<PathBuf> {
        let both = [self.path.clone(), public_path(&self.path)];
        both.into_iter().filter(|path| path.symlink_metadata().is_ok()).collect()
    }
}

/// What happened when a key was allowed on a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Authorized {
    /// It was added.
    Added,
    /// It was there already.
    AlreadyThere,
}

/// The folder with the keys.
#[derive(Debug, Clone)]
pub struct Keys {
    folder: PathBuf,
}

fn public_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".pub");
    name.into()
}

fn kind(algorithm: &Algorithm) -> String {
    match algorithm {
        Algorithm::Ed25519 => "Ed25519".into(),
        Algorithm::Rsa { .. } => "RSA".into(),
        Algorithm::Ecdsa { .. } => "ECDSA".into(),
        other => other.as_str().to_string(),
    }
}

fn read(path: &Path) -> Result<Zeroizing<Vec<u8>>, Error> {
    // Keys are small. The limit keeps a wrong choice from filling the memory.
    let size = std::fs::metadata(path).map_err(|e| Error::from_file_error(path, e))?;
    if !size.is_file() || size.len() > 64 * 1024 {
        return Err(Error::KeyFormat(path.into()));
    }
    std::fs::read(path).map(Zeroizing::new).map_err(|e| Error::from_file_error(path, e))
}

fn is_private(content: &[u8]) -> bool {
    let first = content.split(|byte| *byte == b'\n').next().unwrap_or_default();
    first.starts_with(b"-----BEGIN ") && first.windows(11).any(|part| part == b"PRIVATE KEY")
}

fn parse(path: &Path) -> Result<PrivateKey, Error> {
    PrivateKey::from_openssh(&*read(path)?).map_err(|_| Error::KeyFormat(path.into()))
}

fn text(key: &PrivateKey, path: &Path) -> Result<Zeroizing<String>, Error> {
    key.to_openssh(LineEnding::LF).map_err(|e| Error::from_file_error(path, e))
}

fn protect(key: PrivateKey, passphrase: &str, path: &Path) -> Result<PrivateKey, Error> {
    if passphrase.is_empty() {
        return Ok(key);
    }
    key.encrypt(&mut SysRng, passphrase).map_err(|e| Error::from_file_error(path, e))
}

impl Keys {
    /// Uses this folder, normally `~/.ssh`.
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self { folder: folder.into() }
    }

    /// The folder.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Every key pair in the folder, sorted by name.
    pub fn list(&self) -> Result<Vec<Key>, Error> {
        let entries = match std::fs::read_dir(&self.folder) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(Error::from_file_error(&self.folder, e)),
        };
        let mut keys: Vec<Key> =
            entries.flatten().filter_map(|entry| Self::describe(&entry.path())).collect();
        keys.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(keys)
    }

    fn describe(path: &Path) -> Option<Key> {
        let content = read(path).ok().filter(|content| is_private(content))?;
        let private = PrivateKey::from_openssh(&*content).ok();
        let beside = PublicKey::read_openssh_file(public_path(path)).ok();
        // Only the private file proves what the key is. The other one has the better comment.
        let mut public = match &private {
            Some(key) => key.public_key().clone(),
            None => beside.clone()?,
        };
        if let Some(beside) = beside.filter(|b| b.key_data() == public.key_data()) {
            public.set_comment(beside.comment().clone());
        }
        let exposed = sys::is_exposed(&std::fs::metadata(path).ok()?);
        Some(Key {
            name: path.file_name()?.to_string_lossy().into_owned(),
            path: path.into(),
            kind: kind(&public.algorithm()),
            fingerprint: public.fingerprint(HashAlg::Sha256).to_string(),
            comment: public.comment().as_str_lossy().to_owned(),
            public: public.to_openssh().ok()?.trim().to_string(),
            protected: private.as_ref().map(PrivateKey::is_encrypted),
            exposed,
        })
    }

    fn free_path(&self, name: &str) -> Result<PathBuf, Error> {
        let good = |c: char| c.is_alphanumeric() || "._-@+".contains(c);
        let used = ["config", "known_hosts", "authorized_keys", "environment", "rc"];
        let folded = sys::fold_name(name);
        if name.is_empty()
            || name.starts_with(['.', '-'])
            || folded.ends_with(".pub")
            || name.len() > 200
            || !name.chars().all(good)
            || used.contains(&folded.as_str())
            || sys::check_target(Path::new(name)).is_err()
        {
            let text = "Use letters, numbers, dots, dashes and underscores for the file name.";
            return Err(Error::Invalid(text.into()));
        }
        let path = self.folder.join(name);
        for path in [&path, &public_path(&path)] {
            if path.symlink_metadata().is_ok() {
                return Err(Error::Exists(path.display().to_string()));
            }
        }
        Ok(path)
    }

    fn write(&self, path: &Path, key: &PrivateKey, public: &PublicKey) -> Result<Key, Error> {
        files::create_private_folder(&self.folder)?;
        files::create_private_file(path, text(key, path)?.as_bytes(), 0o600)?;
        let line = public.to_openssh().map_err(|e| Error::from_file_error(path, e));
        let public = line.and_then(|line| {
            files::create_private_file(&public_path(path), format!("{line}\n").as_bytes(), 0o644)
        });
        if let Err(e) = public {
            // Half a pair would block the name. The private file is ours, it was created above.
            let _ = std::fs::remove_file(path);
            return Err(e);
        }
        Self::describe(path).ok_or_else(|| Error::KeyFormat(path.into()))
    }

    /// Creates an Ed25519 key. An empty passphrase leaves it unprotected.
    pub fn create(&self, name: &str, comment: &str, passphrase: &str) -> Result<Key, Error> {
        let path = self.free_path(name)?;
        if comment.contains(char::is_control) {
            return Err(Error::Invalid("The comment must be one line.".into()));
        }
        let mut seed = Zeroizing::new([0; 32]);
        getrandom::fill(&mut *seed).map_err(|e| Error::from_file_error(&path, e))?;
        let pair = Ed25519Keypair::from_seed(&seed);
        let key =
            PrivateKey::new(pair.into(), comment).map_err(|e| Error::from_file_error(&path, e))?;
        // A protected file does not show its comment, so the public one keeps it.
        let public = key.public_key().clone();
        self.write(&path, &protect(key, passphrase, &path)?, &public)
    }

    /// Copies a private key into the folder. The original stays where it is.
    pub fn import(&self, from: &Path) -> Result<Key, Error> {
        let key = parse(from)?;
        let name = from.file_name().unwrap_or_default().to_string_lossy();
        let beside = PublicKey::read_openssh_file(public_path(from)).ok();
        let public = beside.filter(|beside| beside.key_data() == key.public_key().key_data());
        let public = public.unwrap_or_else(|| key.public_key().clone());
        self.write(&self.free_path(&name)?, &key, &public)
    }

    /// Whether the key needs a passphrase.
    pub fn is_protected(path: &Path) -> Result<bool, Error> {
        let content = read(path)?;
        if let Ok(key) = PrivateKey::from_openssh(&*content) {
            return Ok(key.is_encrypted());
        }
        if !is_private(&content) {
            return Err(Error::KeyFormat(path.into()));
        }
        // Older formats say it in plain text.
        Ok(content.windows(9).any(|part| part == b"ENCRYPTED"))
    }

    /// Checks a passphrase. Older formats are checked only when the key is used.
    pub(crate) fn check_passphrase(path: &Path, passphrase: &str) -> Result<(), Error> {
        match parse(path) {
            Ok(key) => key.decrypt(passphrase).map(|_| ()).map_err(|_| Error::Passphrase),
            Err(_) => Ok(()),
        }
    }

    /// Sets, changes or removes the passphrase.
    pub fn change_passphrase(path: &Path, old: &str, new: &str) -> Result<(), Error> {
        let mut key = parse(path)?;
        if key.is_encrypted() {
            key = key.decrypt(old).map_err(|_| Error::Passphrase)?;
        }
        let key = protect(key, new, path)?;
        files::replace_file(path, text(&key, path)?.as_bytes(), 0o600)
    }
}
