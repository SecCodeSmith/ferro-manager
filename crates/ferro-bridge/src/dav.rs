//! The methods of WebDAV, which every system can mount as a drive, and a few short questions for
//! Ferro's extension for VS Code.

use std::io::{ErrorKind, Seek};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use ferro_core::{Kind, Reason};
use ferro_remote::{Connection, Details, SaveError};

use crate::http::{Body, Head, Reply};
use crate::service::{Service, Share};
use crate::view::{explain, make_tag, send_file};
use crate::words::{decode, encode, escape, make_secret, quote};
use crate::{media, sys};

const METHODS: &str = "OPTIONS, GET, HEAD, PUT, POST, DELETE, MKCOL, MOVE, COPY, PROPFIND, \
                       PROPPATCH, LOCK, UNLOCK";
const XML: &str = "application/xml; charset=utf-8";
const JSON: &str = "application/json; charset=utf-8";

/// Why a request was not done.
enum Refusal {
    Status(u16),
    Failed(Reason),
}

impl From<Reason> for Refusal {
    fn from(reason: Reason) -> Self {
        Self::Failed(reason)
    }
}

impl From<SaveError> for Refusal {
    fn from(error: SaveError) -> Self {
        match error {
            SaveError::Failed(reason) => Self::Failed(reason),
            _ => Self::Failed(Reason::Changed),
        }
    }
}

impl From<std::io::Error> for Refusal {
    fn from(error: std::io::Error) -> Self {
        match error.kind() {
            ErrorKind::StorageFull => Self::Failed(Reason::Full),
            // The sender broke off or sent nonsense.
            ErrorKind::UnexpectedEof | ErrorKind::InvalidData => Self::Status(400),
            _ => Self::Failed(Reason::System(error.to_string())),
        }
    }
}

type Answer = Result<Reply, Refusal>;

/// One request for an item of a share.
struct Task<'a> {
    service: &'a Service,
    share: &'a Share,
    server: &'a Arc<Connection>,
    path: PathBuf,
    head: &'a Head,
}

/// Answers a request for the path `rest` in a share.
pub fn answer(
    service: &Service,
    share: &Share,
    rest: &str,
    head: &Head,
    body: &mut Body<'_>,
) -> Reply {
    let Some(path) = find_path(share, rest) else { return Reply::new(403) };
    let task = Task { service, share, server: &share.server, path, head };
    match task.run(body) {
        Ok(reply) => reply,
        Err(Refusal::Status(status)) => Reply::new(status),
        Err(Refusal::Failed(reason)) => explain(&share.server, &reason),
    }
}

/// The path on the server. Nothing if it leads out of the share.
fn find_path(share: &Share, rest: &str) -> Option<PathBuf> {
    let root = Connection::write_path(&share.root)?;
    Connection::read_path(&format!("{root}/{}", decode(rest)?)).ok()
}

impl Task<'_> {
    fn run(&self, body: &mut Body<'_>) -> Answer {
        match (self.head.method.as_str(), self.head.query.as_str()) {
            ("OPTIONS", _) => Ok(Reply::new(200)
                .with("DAV", "1, 2")
                .with("MS-Author-Via", "DAV")
                .with("Allow", METHODS)),
            ("GET", "list") => self.list(),
            ("GET", "stat") => {
                let details = self.find()?;
                Ok(Reply::text(200, JSON, format!("{{{}}}", write_details(&details))))
            }
            ("POST", "view") => {
                let address = self.service.add_view(self.server, &self.path)?;
                Ok(Reply::text(200, JSON, format!("{{\"url\":{}}}", quote(&address))))
            }
            ("GET" | "HEAD", _) if self.find()?.info.kind == Kind::Folder => {
                Ok(Reply::new(405).with("Allow", METHODS))
            }
            ("GET" | "HEAD", _) => Ok(send_file(self.server, &self.path, self.head)?),
            ("PUT", _) => self.write(body),
            ("DELETE", _) => self.delete(),
            ("MKCOL", _) => self.make_folder(),
            ("MOVE", _) => self.move_to(false),
            ("COPY", _) => self.move_to(true),
            ("PROPFIND", _) => self.describe(),
            ("PROPPATCH", _) => {
                self.find()?;
                // Times and marks of Windows are not kept, but saying no would stop the program.
                let text = write_answer(&self.write_address(&self.path, false), "");
                Ok(Reply::text(207, XML, write_answers(&text)))
            }
            ("LOCK", _) => self.lock(),
            ("UNLOCK", _) => Ok(Reply::new(204)),
            _ => Ok(Reply::new(405).with("Allow", METHODS)),
        }
    }

    fn find(&self) -> Result<Details, Refusal> {
        Ok(self.server.read_details(&self.path)?.ok_or(Reason::NotFound)?)
    }

    fn is_root(&self) -> bool {
        self.path == self.share.root
    }

    /// The path of an item in an address. Folders have a slash at the end.
    fn write_address(&self, path: &Path, is_folder: bool) -> String {
        let root = Connection::write_path(&self.share.root).unwrap_or_default();
        let whole = Connection::write_path(path).unwrap_or_default();
        let rest = whole.strip_prefix(root.trim_end_matches('/')).unwrap_or(&whole);
        let base = self.service.write_base(&self.share.name);
        let address = format!("{base}/{}", encode(rest.trim_start_matches('/')));
        match is_folder && !address.ends_with('/') {
            true => address + "/",
            false => address,
        }
    }

    // ----- Reading -----

    /// The items of a folder. A link is described by its target.
    fn read_folder(&self) -> Result<Vec<(String, PathBuf, Details)>, Reason> {
        let mut rows = Vec::new();
        for item in self.server.list_folder(&self.path)? {
            // A name that is no text has no address.
            let Some(name) = Connection::write_path(item.name.as_ref()) else { continue };
            let path = self.path.join(&item.name);
            let details = match item.info.kind {
                Kind::Link => match self.server.read_details(&path)? {
                    Some(details) => details,
                    None => continue,
                },
                _ => Details { info: item.info, is_link: false, is_writable: item.is_writable() },
            };
            if matches!(details.info.kind, Kind::File | Kind::Folder) {
                rows.push((name, path, details));
            }
        }
        Ok(rows)
    }

    fn list(&self) -> Answer {
        let rows = self.read_folder()?;
        let rows = rows.iter().map(|(name, _, details)| {
            format!("{{\"name\":{},{}}}", quote(name), write_details(details))
        });
        Ok(Reply::text(200, JSON, format!("[{}]", rows.collect::<Vec<_>>().join(","))))
    }

    fn describe(&self) -> Answer {
        let details = self.find()?;
        let name = self.path.file_name().and_then(|name| Connection::write_path(name.as_ref()));
        let name = name.filter(|_| !self.is_root()).unwrap_or_else(|| self.share.name.clone());
        let is_folder = details.info.kind == Kind::Folder;
        let write = |name: &str, path: &Path, details: &Details| {
            let address = self.write_address(path, details.info.kind == Kind::Folder);
            write_answer(&address, &write_properties(name, path, details))
        };
        let mut text = write(&name, &self.path, &details);
        if is_folder && self.head.field("depth") != Some("0") {
            for (name, path, details) in self.read_folder()? {
                text += &write(&name, &path, &details);
            }
        }
        Ok(Reply::text(207, XML, write_answers(&text)))
    }

    // ----- Changing -----

    /// The content is complete on this computer before anything happens on the server.
    fn write(&self, body: &mut Body<'_>) -> Answer {
        if self.head.field("content-range").is_some() {
            return Err(Refusal::Status(400));
        }
        // Otherwise a program with a mistake would empty the file.
        if self.head.field("content-length").or(self.head.field("transfer-encoding")).is_none() {
            return Err(Refusal::Status(411));
        }
        let exists = self.server.read_details(&self.path)?.is_some();
        let must_be_new = self.head.field("if-none-match") == Some("*");
        let must_exist = self.head.field("if-match") == Some("*");
        if (exists && must_be_new) || (!exists && must_exist) {
            return Err(Refusal::Status(412));
        }
        let mut file = sys::create_passing_file(&self.service.folder)?;
        let size = std::io::copy(body, &mut file)?;
        file.rewind()?;
        self.server.write_file(&self.path, &mut file, size)?;
        Ok(Reply::new(if exists { 204 } else { 201 }))
    }

    fn delete(&self) -> Answer {
        if self.is_root() {
            return Err(Refusal::Status(403));
        }
        self.server.remove_item(&self.path)?;
        Ok(Reply::new(204))
    }

    fn make_folder(&self) -> Answer {
        match self.server.make_folder(&self.path) {
            Ok(()) => Ok(Reply::new(201)),
            Err(Reason::Exists) => Err(Refusal::Status(405)),
            // The folder above is missing.
            Err(Reason::NotFound) => Err(Refusal::Status(409)),
            Err(reason) => Err(reason.into()),
        }
    }

    /// Where an item should go, from the header with a whole address.
    fn find_target(&self) -> Option<PathBuf> {
        let target = self.head.field("destination")?;
        let path = match target.split_once("://") {
            Some((_, rest)) => &rest[rest.find('/')?..],
            None => target,
        };
        let base = self.service.write_base(&self.share.name);
        let rest = path.trim_start_matches('/').strip_prefix(base.trim_start_matches('/'))?;
        find_path(self.share, rest.strip_prefix('/')?.trim_end_matches('/'))
    }

    fn move_to(&self, keeps_original: bool) -> Answer {
        let target = self.find_target().ok_or(Refusal::Status(403))?;
        if self.is_root() || target == self.share.root {
            return Err(Refusal::Status(403));
        }
        let can_replace = self.head.field("overwrite") != Some("F");
        let is_there = self.server.has_item(&target)?;
        if is_there && !can_replace {
            return Err(Refusal::Status(412));
        }
        if keeps_original {
            self.copy_file(&target)?;
        } else {
            self.server.move_item(&self.path, &target, can_replace)?;
        }
        Ok(Reply::new(if is_there { 204 } else { 201 }))
    }

    /// Programs copy folders file by file.
    fn copy_file(&self, target: &Path) -> Result<(), Refusal> {
        if self.find()?.info.kind != Kind::File {
            return Err(Refusal::Status(403));
        }
        if target == self.path {
            return Ok(());
        }
        let mut file = sys::create_passing_file(&self.service.folder)?;
        let source = self.server.open_file(&self.path, 0)?;
        let mut source = std::io::BufReader::with_capacity(256 * 1024, source);
        let size = std::io::copy(&mut source, &mut file)?;
        file.rewind()?;
        Ok(self.server.write_file(target, &mut file, size)?)
    }

    /// Programs of Windows only write to files that they could lock. Saving replaces whole files,
    /// so a lock for real is not needed.
    fn lock(&self) -> Answer {
        let is_new = self.server.read_details(&self.path)?.is_none();
        if is_new {
            self.server.write_file(&self.path, &mut std::io::empty(), 0)?;
        }
        let lock = format!("opaquelocktoken:{}", make_secret()?);
        let text = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<D:prop xmlns:D=\"DAV:\">\
             <D:lockdiscovery><D:activelock><D:locktype><D:write/></D:locktype><D:lockscope>\
             <D:exclusive/></D:lockscope><D:depth>0</D:depth><D:timeout>Second-3600</D:timeout>\
             <D:locktoken><D:href>{lock}</D:href></D:locktoken><D:lockroot><D:href>{}</D:href>\
             </D:lockroot></D:activelock></D:lockdiscovery></D:prop>",
            self.write_address(&self.path, false)
        );
        let reply = Reply::text(if is_new { 201 } else { 200 }, XML, text);
        Ok(reply.with("Lock-Token", format!("<{lock}>")))
    }
}

/// The parts of a JSON object.
fn write_details(details: &Details) -> String {
    let info = &details.info;
    let time = info.modified.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    format!(
        "\"type\":\"{}\",\"size\":{},\"mtime\":{},\"link\":{},\"readonly\":{}",
        if info.kind == Kind::Folder { "folder" } else { "file" },
        info.size,
        time.as_millis(),
        details.is_link,
        !details.is_writable,
    )
}

fn write_properties(name: &str, path: &Path, details: &Details) -> String {
    let info = &details.info;
    let mut text = format!(
        "<D:displayname>{}</D:displayname><D:getlastmodified>{}</D:getlastmodified>",
        escape(name),
        httpdate::fmt_http_date(info.modified),
    );
    text += &match info.kind {
        Kind::Folder => "<D:resourcetype><D:collection/></D:resourcetype>".to_string(),
        _ => format!(
            "<D:resourcetype/><D:getcontentlength>{}</D:getcontentlength>\
             <D:getcontenttype>{}</D:getcontenttype><D:getetag>{}</D:getetag>",
            info.size,
            media::find_type(path),
            make_tag(info),
        ),
    };
    text + "<D:supportedlock><D:lockentry><D:lockscope><D:exclusive/></D:lockscope><D:locktype>\
            <D:write/></D:locktype></D:lockentry></D:supportedlock>"
}

fn write_answer(address: &str, properties: &str) -> String {
    format!(
        "<D:response><D:href>{address}</D:href><D:propstat><D:prop>{properties}</D:prop>\
         <D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>\n"
    )
}

fn write_answers(answers: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <D:multistatus xmlns:D=\"DAV:\">\n{answers}</D:multistatus>\n"
    )
}
