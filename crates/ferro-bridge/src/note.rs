//! A private file that tells the extension for VS Code how to reach Ferro.

use std::io::Write;
use std::net::{Ipv4Addr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::service::Service;
use crate::sys;
use crate::words::{make_secret, quote};

/// The file of this program.
pub fn find_path(folder: &Path) -> PathBuf {
    folder.join(format!("{}.json", std::process::id()))
}

/// Writes which servers can be reached, and through which share.
pub fn write(service: &Service, servers: &[(String, String)]) -> std::io::Result<()> {
    let servers = servers.iter().map(|(address, share)| {
        format!("{{\"address\":{},\"path\":{}}}", quote(address), quote(&service.write_base(share)))
    });
    let text = format!(
        "{{\"version\":1,\"port\":{},\"token\":{},\"servers\":[{}]}}\n",
        service.port,
        quote(&service.token),
        servers.collect::<Vec<_>>().join(",")
    );
    // A reader never sees half of it.
    let part = service.folder.join(format!(".ferro-{}", make_secret()?));
    sys::create_private_file(&part)?.write_all(text.as_bytes())?;
    std::fs::rename(&part, find_path(&service.folder))
}

/// Removes the files of programs that ended without doing it.
pub fn remove_old(folder: &Path) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let port = text
            .strip_prefix("{\"version\":1,\"port\":")
            .and_then(|rest| rest.split(',').next()?.parse().ok());
        let Some(port) = port else { continue };
        let at = (Ipv4Addr::LOCALHOST, port).into();
        if TcpStream::connect_timeout(&at, Duration::from_millis(300)).is_err() {
            let _ = std::fs::remove_file(path);
        }
    }
}
