//! Tests for `openspec/changes/add-remote-connections/specs/server-connections`.
#![allow(clippy::unwrap_used)]

mod common;

use std::fs;
#[cfg(unix)]
use std::process::Command;

#[cfg(unix)]
use common::user;
use common::{Server, local_mode, run, text};
use ferro_remote::{Error, Keys, Login, Profile, Settings, Trust, connect};

fn profile(name: &str) -> Profile {
    Profile {
        name: name.into(),
        host: "example.org".into(),
        port: 22,
        user: "anna".into(),
        folder: String::new(),
        login: Login::Agent,
    }
}

/// Scenario: Save a connection
#[test]
fn save_change_remove() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("config/ferro");
    let settings = Settings::new(&folder);
    assert_eq!(settings.load().unwrap(), []);
    settings.save(None, profile("Web")).unwrap();
    let key = Profile {
        login: Login::Key(dir.path().join("id")),
        folder: "/srv".into(),
        port: 2222,
        ..profile("backup")
    };
    settings.save(None, key.clone()).unwrap();
    assert_eq!(settings.load().unwrap(), [key.clone(), profile("Web")]);
    assert!(matches!(settings.save(None, profile("Web")), Err(Error::Exists(_))));
    assert!(matches!(settings.save(Some("backup"), profile("Web")), Err(Error::Exists(_))));
    settings.save(Some("Web"), Profile { login: Login::Password, ..profile("Site") }).unwrap();
    assert_eq!(local_mode(&folder.join("connections.toml"), 0o600), 0o600);
    settings.remove("Site").unwrap();
    assert_eq!(settings.load().unwrap(), [key]);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1, "no temporary file is left");
}

/// Scenario: Settings file is damaged
#[test]
fn damaged_settings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("connections.toml");
    fs::write(&path, "[[connection]]\nname = 3").unwrap();
    let settings = Settings::new(dir.path());
    assert!(matches!(settings.save(None, profile("Web")), Err(Error::File { .. })));
    assert_eq!(fs::read_to_string(path).unwrap(), "[[connection]]\nname = 3");
}

/// Scenario: Unusable values
#[test]
fn unusable_values() {
    let good = profile("Web");
    good.check().unwrap();
    Profile { host: "2001:db8::1".into(), ..good.clone() }.check().unwrap();
    let bad = [
        Profile { name: " ".into(), ..good.clone() },
        Profile { host: String::new(), ..good.clone() },
        Profile { host: "-oProxyCommand=x".into(), ..good.clone() },
        Profile { host: "a b".into(), ..good.clone() },
        Profile { host: "*".into(), ..good.clone() },
        Profile { host: "anna@example.org".into(), ..good.clone() },
        Profile { port: 0, ..good.clone() },
        Profile { user: String::new(), ..good.clone() },
        Profile { folder: "srv".into(), ..good.clone() },
        Profile { login: Login::Key("id".into()), ..good },
    ];
    for profile in bad {
        assert!(matches!(profile.check(), Err(Error::Invalid(_))), "{profile:?}");
    }
}

/// Scenario: New server
#[test]
fn new_server() {
    let server = Server::start();
    let hosts = server.path("ssh/known_hosts");
    // A missing line break must not damage the earlier line.
    let earlier = format!("other.example {}", server.host_key("ecdsa").public);
    fs::write(&hosts, &earlier).unwrap();
    let mut handshake = connect(&server.profile(), &server.ssh()).unwrap();
    assert_eq!(*handshake.trust(), Trust::New);
    assert_eq!(handshake.fingerprint(), server.host_key("ed25519").fingerprint);
    assert_eq!(handshake.login("").err(), Some(Error::NotTrusted));
    handshake.accept().unwrap();
    let connection = handshake.login("").unwrap();
    assert_eq!(connection.home(), server.there("home"));
    assert!(fs::read_to_string(&hosts).unwrap().starts_with(&format!("{earlier}\n[127.0.0.1]:")));
    assert_eq!(*connect(&server.profile(), &server.ssh()).unwrap().trust(), Trust::Known);
    // OpenSSH agrees.
    let name = format!("[127.0.0.1]:{}", server.port);
    let found = run("ssh-keygen", &["-F", &name, "-f", &text(&hosts)]);
    assert!(found.contains("ssh-ed25519"));
}

fn write_hosts(server: &Server, marker: &str, key: &str) -> String {
    let line = format!("{marker}[127.0.0.1]:{} {key}\n", server.port);
    fs::write(server.path("ssh/known_hosts"), &line).unwrap();
    line
}

/// Scenario: Changed host key
#[test]
fn changed_host_key() {
    let server = Server::start();
    let other = server.keys().create("other", "", "").unwrap();
    let line = write_hosts(&server, "", &other.public);
    let mut handshake = connect(&server.profile(), &server.ssh()).unwrap();
    assert_eq!(*handshake.trust(), Trust::Changed { file: server.path("ssh/known_hosts") });
    assert_eq!(handshake.accept(), Err(Error::NotTrusted));
    assert_eq!(handshake.login("").err(), Some(Error::NotTrusted));
    assert_eq!(fs::read_to_string(server.path("ssh/known_hosts")).unwrap(), line);
}

/// Scenario: Revoked host key
#[test]
fn revoked_host_key() {
    let server = Server::start();
    write_hosts(&server, "@revoked ", &server.host_key("ed25519").public);
    let mut handshake = connect(&server.profile(), &server.ssh()).unwrap();
    assert_eq!(*handshake.trust(), Trust::Revoked);
    assert_eq!(handshake.accept(), Err(Error::NotTrusted));
}

/// Scenario: Server with several host keys
#[test]
fn several_host_keys() {
    let server = Server::start();
    for name in ["ecdsa", "ed25519"] {
        let key = server.host_key(name);
        write_hosts(&server, "", &key.public);
        let handshake = connect(&server.profile(), &server.ssh()).unwrap();
        assert_eq!(*handshake.trust(), Trust::Known, "{name}");
        assert_eq!(handshake.fingerprint(), key.fingerprint);
    }
}

/// Scenario: Hashed name
#[test]
fn hashed_name() {
    let server = Server::start();
    write_hosts(&server, "", &server.host_key("ed25519").public);
    let hosts = server.path("ssh/known_hosts");
    run("ssh-keygen", &["-H", "-f", &text(&hosts)]);
    assert!(fs::read_to_string(&hosts).unwrap().starts_with("|1|"));
    assert_eq!(*connect(&server.profile(), &server.ssh()).unwrap().trust(), Trust::Known);
}

/// Scenario: Protected key
#[test]
fn protected_key() {
    let server = Server::start();
    let mut handshake = connect(&server.profile(), &server.ssh()).unwrap();
    handshake.accept().unwrap();
    Keys::change_passphrase(&server.path("ssh/id_test"), "", "blue whale").unwrap();
    assert_eq!(handshake.login("red whale").err(), Some(Error::Passphrase));
    handshake.login("blue whale").unwrap();
}

/// Scenario: Wrong password
#[test]
fn wrong_password() {
    let server = Server::start();
    let profile = Profile { login: Login::Password, ..server.profile() };
    let mut handshake = connect(&profile, &server.ssh()).unwrap();
    handshake.accept().unwrap();
    assert!(matches!(handshake.login("surely wrong"), Err(Error::Refused(_))));
}

#[cfg(unix)]
#[test]
#[ignore = "run by ssh_agent, which prepares the agent"]
fn agent_child() {
    let port = std::env::var("FERRO_TEST_PORT").unwrap().parse().unwrap();
    let user = user();
    let profile = Profile { host: "127.0.0.1".into(), port, user, ..profile("Agent") };
    let ssh = std::env::var("FERRO_TEST_SSH").unwrap();
    let mut handshake = connect(&profile, ssh.as_ref()).unwrap();
    handshake.accept().unwrap();
    handshake.login("").unwrap();
}

/// Scenario: SSH agent
#[cfg(unix)]
#[test]
fn ssh_agent() {
    let server = Server::start();
    let socket = server.path("agent");
    let mut agent = Command::new("ssh-agent");
    agent.arg("-D").arg("-a").arg(&socket);
    let mut agent = agent.stdout(std::process::Stdio::null()).spawn().unwrap();
    while !socket.exists() {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let child = || {
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "agent_child", "--ignored"])
            .env("SSH_AUTH_SOCK", &socket)
            .env("FERRO_TEST_PORT", server.port.to_string())
            .env("FERRO_TEST_SSH", server.ssh())
            .output()
            .unwrap()
    };
    let empty = child();
    // The wrong key first: it must not be the only one that is tried.
    server.keys().create("another", "", "").unwrap();
    for key in ["ssh/another", "ssh/id_test"] {
        let add = Command::new("ssh-add")
            .arg("-q")
            .arg(server.path(key))
            .env("SSH_AUTH_SOCK", &socket)
            .status();
        assert!(add.unwrap().success());
    }
    let full = child();
    agent.kill().unwrap();
    agent.wait().unwrap();
    assert!(!empty.status.success());
    assert!(full.status.success(), "{}", String::from_utf8_lossy(&full.stdout));
}

/// Scenario: SSH agent
#[cfg(windows)]
#[test]
fn windows_ssh_agent() {
    let server = Server::start();
    let profile = Profile { login: Login::Agent, ..server.profile() };
    let mut handshake = connect(&profile, &server.ssh()).unwrap();
    handshake.accept().unwrap();
    // The agent is a service of Windows, and every program uses the same one.
    let has_agent = std::fs::read_dir(r"\\.\pipe\").is_ok_and(|mut pipes| {
        pipes.any(|pipe| pipe.is_ok_and(|pipe| pipe.file_name() == "openssh-ssh-agent"))
    });
    if !has_agent {
        assert!(matches!(handshake.login(""), Err(Error::Refused(_))));
        return eprintln!("left out: the service ssh-agent does not run");
    }
    assert!(matches!(handshake.login(""), Err(Error::Refused(_))));
    let windows = std::env::var("SystemRoot").unwrap();
    let ssh_add = |option: &str| {
        let mut command =
            std::process::Command::new(format!(r"{windows}\System32\OpenSSH\ssh-add.exe"));
        command.arg(option).arg(server.path("ssh/id_test")).status().unwrap().success()
    };
    assert!(ssh_add("-q"));
    let result = handshake.login("");
    assert!(ssh_add("-d"));
    result.unwrap();
}

/// OpenSSH for Windows and editors there write both kinds of line ends.
#[test]
fn line_ends() {
    let server = Server::start();
    let key = server.host_key("ed25519").public;
    let line = format!("[127.0.0.1]:{} {key}", server.port);
    let other = format!("other.example {key}");
    for text in [format!("{other}\r\n{line}\r\n"), format!("# mine\r\n\r\n{line}\n{other}")] {
        fs::write(server.path("ssh/known_hosts"), text).unwrap();
        assert_eq!(*connect(&server.profile(), &server.ssh()).unwrap().trust(), Trust::Known);
    }
    fs::write(server.path("ssh/known_hosts"), format!("{other}\r\n")).unwrap();
    let mut handshake = connect(&server.profile(), &server.ssh()).unwrap();
    assert_eq!(*handshake.trust(), Trust::New);
    handshake.accept().unwrap();
    assert_eq!(*connect(&server.profile(), &server.ssh()).unwrap().trust(), Trust::Known);
    // A key file can have them as well.
    let path = server.path("ssh/id_test");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replace('\n', "\r\n")).unwrap();
    assert_eq!(server.keys().list().unwrap().len(), 1);
    if cfg!(windows) {
        handshake.login("").unwrap();
    }
}

#[test]
fn nobody_there() {
    let server = Server::start();
    let mut profile = server.profile();
    drop(server);
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(connect(&profile, dir.path()), Err(Error::Unreachable { .. })));
    profile.host = "name.invalid".into();
    assert!(matches!(connect(&profile, dir.path()), Err(Error::Unreachable { .. })));
}
