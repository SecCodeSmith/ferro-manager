//! Reaching a server, proving both sides, and reading its folders.

use std::ffi::OsString;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ferro_core::{FileInfo, Kind, Reason};
use ssh_key::PublicKey;
use ssh2::{
    ErrorCode, FileStat, KeyboardInteractivePrompt, MethodType, OpenFlags, OpenType, Prompt,
    Session, Sftp,
};

use crate::error::Error;
use crate::hosts::{self, Known, Trust};
use crate::keys::{Authorized, Key, Keys};
use crate::settings::{Login, Profile};
use crate::sys;

const CONNECT: Duration = Duration::from_secs(10);
/// The longest wait for one answer of the server.
const ANSWER: Duration = Duration::from_secs(20);
/// A quiet connection is used this often, so that no router or server closes it.
const ALIVE: Duration = Duration::from_secs(30);

/// A server that was reached. Nothing secret was sent yet.
pub struct Handshake {
    session: Session,
    profile: Profile,
    known: Known,
    key: PublicKey,
    trust: Trust,
}

/// Reaches a server and compares its host key with `known_hosts` in the `ssh` folder.
pub fn connect(profile: &Profile, ssh: &Path) -> Result<Handshake, Error> {
    profile.check()?;
    let known = Known::read(ssh, &profile.host, profile.port)?;
    let fail =
        |reason: String| Error::Unreachable { host: profile.host.clone(), reason: reason.clone() };
    let addresses = (profile.host.as_str(), profile.port).to_socket_addrs();
    let mut result = Err(fail("the name has no address".into()));
    for address in addresses.map_err(|e| fail(e.to_string()))? {
        result = TcpStream::connect_timeout(&address, CONNECT).map_err(|e| fail(e.to_string()));
        if result.is_ok() {
            break;
        }
    }
    let stream = result?;
    // Only speed is lost without it.
    let _ = stream.set_nodelay(true);
    let ssh = |e: ssh2::Error| fail(e.message().to_string());
    let mut session = Session::new().map_err(ssh)?;
    session.set_timeout(ANSWER.as_millis() as u32);
    session.set_tcp_stream(stream);
    session.method_pref(MethodType::HostKey, &known.preference()).map_err(ssh)?;
    session.handshake().map_err(ssh)?;
    let key = session.host_key().and_then(|(bytes, _)| PublicKey::from_bytes(bytes).ok());
    let key = key.ok_or_else(|| fail("the server has no usable host key".into()))?;
    let trust = known.check_host_key(&key);
    Ok(Handshake { session, profile: profile.clone(), known, key, trust })
}

/// Answers every hidden question with the password.
struct Answers<'a>(&'a str);

impl KeyboardInteractivePrompt for Answers<'_> {
    fn prompt<'a>(&mut self, _: &str, _: &str, prompts: &[Prompt<'a>]) -> Vec<String> {
        let answer = |p: &Prompt| if p.echo { String::new() } else { self.0.to_string() };
        prompts.iter().map(answer).collect()
    }
}

impl Handshake {
    /// What is known about the host key.
    pub fn trust(&self) -> &Trust {
        &self.trust
    }

    /// The host key as `SHA256:…`.
    pub fn fingerprint(&self) -> String {
        hosts::fingerprint(&self.key)
    }

    /// Remembers a new host key. A changed or revoked one is never accepted.
    pub fn accept(&mut self) -> Result<(), Error> {
        match self.trust {
            Trust::Known => Ok(()),
            Trust::New => {
                self.known.add_host_key(&self.key)?;
                self.trust = Trust::Known;
                Ok(())
            }
            Trust::Changed { .. } | Trust::Revoked => Err(Error::NotTrusted),
        }
    }

    /// Logs in. `secret` is the password, or the passphrase of the key. After a wrong secret it
    /// can be called again.
    pub fn login(&self, secret: &str) -> Result<Arc<Connection>, Error> {
        if self.trust != Trust::Known {
            return Err(Error::NotTrusted);
        }
        let (session, user) = (&self.session, self.profile.user.as_str());
        let refused = |e: ssh2::Error| match e.code() {
            ErrorCode::Session(-18 | -19) => Error::Refused(match self.profile.login {
                Login::Password => "wrong user or password".into(),
                _ => "wrong user, or this key is not allowed there".into(),
            }),
            _ => Error::Refused(e.message().to_string()),
        };
        match &self.profile.login {
            Login::Password => {
                let methods = session.auth_methods(user).map_err(refused)?.to_string();
                if methods.split(',').any(|method| method == "password") {
                    session.userauth_password(user, secret).map_err(refused)?;
                } else {
                    let mut answers = Answers(secret);
                    session.userauth_keyboard_interactive(user, &mut answers).map_err(refused)?;
                }
            }
            Login::Key(path) => {
                let protected = Keys::is_protected(path)?;
                if protected {
                    Keys::check_passphrase(path, secret)?;
                }
                let secret = protected.then_some(secret);
                sys::login_with_key(session, user, path, secret).map_err(refused)?;
            }
            Login::Agent => self.login_with_agent()?,
        }
        if !session.authenticated() {
            return Err(Error::Refused("one more step is needed that Ferro does not know".into()));
        }
        Connection::open(session.clone(), self.profile.clone())
    }

    fn login_with_agent(&self) -> Result<(), Error> {
        let refused = |text: &str| Error::Refused(text.into());
        let missing = |_| refused("no SSH agent is running");
        let mut agent = self.session.agent().map_err(missing)?;
        agent.connect().map_err(missing)?;
        agent.list_identities().map_err(missing)?;
        let keys = agent.identities().map_err(missing)?;
        if keys.is_empty() {
            return Err(refused("the SSH agent has no keys"));
        }
        if keys.iter().any(|key| agent.userauth(&self.profile.user, key).is_ok()) {
            return Ok(());
        }
        Err(refused("no key of the SSH agent was accepted"))
    }
}

/// One row of a folder on the server.
#[derive(Debug, Clone)]
pub struct Item {
    /// The exact name.
    pub name: OsString,
    /// It is a folder, or a link to one.
    pub folder: bool,
    /// Kind, size and time of the item itself.
    pub info: FileInfo,
    /// The permissions.
    pub(crate) mode: u32,
    /// Where a link points to.
    pub link: Option<PathBuf>,
}

/// An open connection.
pub struct Connection {
    /// Empty only while it is dropped.
    wire: Option<(Session, Sftp)>,
    profile: Profile,
    home: PathBuf,
    lost: AtomicBool,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Connection").field(&self.profile.address()).finish()
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // Saying goodbye can wait for the network, and the caller may be the window.
        if let Some((session, sftp)) = self.wire.take() {
            std::thread::spawn(move || {
                drop(sftp);
                let _ = session.disconnect(None, "closed", None);
            });
        }
    }
}

pub(crate) fn read_attributes(stat: &FileStat) -> (FileInfo, u32) {
    let kind = if stat.file_type().is_symlink() {
        Kind::Link
    } else if stat.is_dir() {
        Kind::Folder
    } else if stat.is_file() {
        Kind::File
    } else {
        Kind::Special
    };
    let modified = UNIX_EPOCH + Duration::from_secs(stat.mtime.unwrap_or(0).min(1 << 40));
    let info = FileInfo { kind, size: stat.size.unwrap_or(0), modified };
    (info, stat.perm.unwrap_or(0o600) & 0o777)
}

pub(crate) fn make_attributes(mode: Option<u32>, modified: Option<SystemTime>) -> FileStat {
    let time = modified.map(|m| m.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()));
    FileStat { size: None, uid: None, gid: None, perm: mode, atime: time, mtime: time }
}

impl Connection {
    fn open(session: Session, profile: Profile) -> Result<Arc<Self>, Error> {
        let server = |e: ssh2::Error| Error::Server(e.message().to_string());
        let sftp = session.sftp().map_err(server)?;
        let home = sys::find_real_path(&sftp, Path::new(".")).map_err(server)?;
        let home = sys::from_server(home);
        let lost = AtomicBool::new(false);
        let connection = Arc::new(Self { wire: Some((session, sftp)), profile, home, lost });
        let weak = Arc::downgrade(&connection);
        std::thread::spawn(move || keep_connection_alive(&weak));
        Ok(connection)
    }

    /// The settings it was opened with.
    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    /// The home folder of the user on the server.
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// The folder to show first.
    pub fn first_folder(&self) -> PathBuf {
        match self.profile.folder.as_str() {
            "" => self.home.clone(),
            folder => sys::from_server(folder.into()),
        }
    }

    /// It was closed or does not answer. Connect again to go on.
    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }

    /// Stops using it. Running transfers end with an error.
    pub fn close(&self) {
        self.lost.store(true, Ordering::Relaxed);
    }

    pub(crate) fn sftp(&self) -> Result<&Sftp, Reason> {
        match &self.wire {
            Some((_, sftp)) if !self.is_lost() => Ok(sftp),
            _ => Err(self.lost_reason()),
        }
    }

    fn lost_reason(&self) -> Reason {
        Reason::System(Error::Lost.to_string())
    }

    /// Translates an error, and notices when the connection itself is broken.
    pub(crate) fn explain_error(&self, error: &ssh2::Error) -> Reason {
        match error.code() {
            ErrorCode::SFTP(2 | 10) => Reason::NotFound,
            ErrorCode::SFTP(3 | 12) => Reason::Permission,
            ErrorCode::SFTP(11) => Reason::Exists,
            ErrorCode::SFTP(14 | 15) => Reason::Full,
            ErrorCode::SFTP(6 | 7) => {
                self.close();
                self.lost_reason()
            }
            ErrorCode::SFTP(_) | ErrorCode::Session(-31) => {
                Reason::System(format!("the server reported: {}", error.message()))
            }
            ErrorCode::Session(_) => {
                self.close();
                self.lost_reason()
            }
        }
    }

    /// Reads and writes report less detail, so a small question shows what is broken.
    pub(crate) fn explain_io_error(&self, error: &std::io::Error) -> Reason {
        let answer = self.sftp().and_then(|sftp| {
            sftp.stat(&sys::to_server(&self.home)?).map(|_| ()).map_err(|e| self.explain_error(&e))
        });
        match answer {
            Err(reason) if self.is_lost() => reason,
            _ => Reason::System(format!("the server reported: {error}")),
        }
    }

    /// Details of the item itself. A link is not followed.
    pub(crate) fn read_info(&self, path: &Path) -> Result<Option<(FileInfo, u32)>, Reason> {
        match self.sftp()?.lstat(&sys::to_server(path)?) {
            Ok(stat) => Ok(Some(read_attributes(&stat))),
            Err(e) => match self.explain_error(&e) {
                Reason::NotFound => Ok(None),
                reason => Err(reason),
            },
        }
    }

    /// Reads a folder.
    pub fn list_folder(&self, folder: &Path) -> Result<Vec<Item>, Reason> {
        let sftp = self.sftp()?;
        let mut items = Vec::new();
        let sent = sys::to_server(folder)?;
        let found = sys::read_server_folder(sftp, &sent).map_err(|e| self.explain_error(&e))?;
        for (path, stat) in found {
            // A server must not be able to choose a path outside of the folder.
            let Some(name) = extract_plain_name(&sent, &path) else { continue };
            let (info, mode) = read_attributes(&stat);
            let is_link = info.kind == Kind::Link;
            // Nothing can be asked about a name that cannot be sent.
            let path = folder.join(&name);
            let path = sys::to_server(&path).ok().filter(|_| is_link);
            let link = is_link.then(|| {
                path.as_deref().map_or_else(PathBuf::new, |path| sys::read_server_link(sftp, path))
            });
            let folder = info.kind == Kind::Folder
                || path.is_some_and(|path| sftp.stat(&path).is_ok_and(|stat| stat.is_dir()));
            items.push(Item { name, folder, info, mode, link });
        }
        Ok(items)
    }

    /// Allows a key to log in as this user, by adding it to `~/.ssh/authorized_keys`.
    pub fn authorize_key(&self, key: &Key) -> Result<Authorized, Error> {
        let sftp = self.sftp().map_err(|_| Error::Lost)?;
        let server = |e: ssh2::Error| {
            self.explain_error(&e);
            Error::Server(e.message().to_string())
        };
        let io = |e: std::io::Error| Error::Server(e.to_string());
        let home = sys::to_server(&self.home).map_err(|e| Error::Server(e.to_string()))?;
        let folder = home.join(".ssh");
        if sftp.stat(&folder).is_err() {
            sftp.mkdir(&folder, 0o700).map_err(server)?;
        }
        let path = folder.join("authorized_keys");
        let mut before = Vec::new();
        match sftp.open(&path) {
            Ok(mut file) => {
                std::io::Read::read_to_end(&mut file, &mut before).map_err(io)?;
            }
            Err(e) if self.explain_error(&e) == Reason::NotFound => {}
            Err(e) => return Err(server(e)),
        }
        let body = key.public.split(' ').nth(1).unwrap_or(&key.public);
        let there = String::from_utf8_lossy(&before).lines().any(|line| {
            !line.trim_start().starts_with('#') && line.split_whitespace().any(|w| w == body)
        });
        if there {
            return Ok(Authorized::AlreadyThere);
        }
        // The line is added at the end, so no other key can get lost.
        let flags = OpenFlags::WRITE | OpenFlags::APPEND | OpenFlags::CREATE;
        let mut file = sftp.open_mode(&path, flags, 0o600, OpenType::File).map_err(server)?;
        let gap = if before.is_empty() || before.ends_with(b"\n") { "" } else { "\n" };
        let line = format!("{gap}{}\n", key.public);
        std::io::Write::write_all(&mut file, line.as_bytes()).map_err(io)?;
        file.close().map_err(server)?;
        Ok(Authorized::Added)
    }
}

/// The name of an item inside a folder, or nothing if the server sent a path.
fn extract_plain_name(folder: &Path, path: &Path) -> Option<OsString> {
    let mut parts = path.strip_prefix(folder).ok()?.components();
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(name)), None) => Some(name.to_os_string()),
        _ => None,
    }
}

fn keep_connection_alive(connection: &Weak<Connection>) {
    let mut waited = Duration::ZERO;
    loop {
        std::thread::sleep(Duration::from_secs(1));
        waited += Duration::from_secs(1);
        let Some(connection) = connection.upgrade() else { return };
        if connection.is_lost() {
            return;
        }
        if waited >= ALIVE {
            waited = Duration::ZERO;
            // The answer is not needed. A broken connection marks itself.
            let _ = connection.read_info(&connection.home);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Scenario: Server sends a path as a name
    #[test]
    fn names_from_the_server() {
        let folder = Path::new("/srv/data");
        let name = |sent: &str| extract_plain_name(folder, &folder.join(sent));
        assert_eq!(name("report.pdf"), Some("report.pdf".into()));
        for bad in ["../x", "a/b", "/etc/passwd", "..", "", "x/../../y"] {
            assert_eq!(name(bad), None, "{bad}");
        }
    }
}
