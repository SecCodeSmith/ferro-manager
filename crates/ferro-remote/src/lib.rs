//! SSH connections, SSH keys and file transfers over SFTP for the Ferro file manager.
//!
//! [`connect`] reaches a server and checks its host key. Only then can [`Handshake::login`] send
//! a password or use a key. A [`Connection`] lists folders, and [`Transfer::start`] copies items
//! between this computer and a server, or between two servers.
//!
//! A [`WorkingCopy`] is a file of a server that is edited here.
//!
//! The behaviour is specified in `openspec/changes/add-remote-connections` and
//! `openspec/changes/add-server-functions`.

mod access;
mod connection;
mod edit;
mod error;
mod files;
mod hosts;
mod keys;
mod names;
mod place;
mod removal;
mod rights;
mod settings;
mod storage;
mod sys;
mod transfer;
mod upload;

pub use access::{Details, ServerReader};
pub use connection::{Connection, Handshake, Item, connect};
pub use edit::{SaveError, Stamp, WorkingCopy};
pub use error::Error;
pub use hosts::Trust;
pub use keys::{Authorized, Key, Keys};
pub use place::Place;
pub use removal::Removal;
pub use rights::Rights;
pub use settings::{Login, Profile, Settings};
pub use transfer::Transfer;
pub use upload::Content;
pub use zeroize::Zeroizing;
