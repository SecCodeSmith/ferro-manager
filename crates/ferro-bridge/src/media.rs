//! Which files are pictures, videos and the like.

use std::path::Path;

/// What can show a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Picture,
    /// Video and sound.
    Film,
    /// A document that browsers show.
    Document,
}

/// The endings with their types in HTTP.
const TYPES: &[(&str, &str, Kind)] = &[
    ("avif", "image/avif", Kind::Picture),
    ("bmp", "image/bmp", Kind::Picture),
    ("gif", "image/gif", Kind::Picture),
    ("ico", "image/x-icon", Kind::Picture),
    ("jpeg", "image/jpeg", Kind::Picture),
    ("jpg", "image/jpeg", Kind::Picture),
    ("png", "image/png", Kind::Picture),
    ("svg", "image/svg+xml", Kind::Picture),
    ("tif", "image/tiff", Kind::Picture),
    ("tiff", "image/tiff", Kind::Picture),
    ("webp", "image/webp", Kind::Picture),
    ("aac", "audio/aac", Kind::Film),
    ("flac", "audio/flac", Kind::Film),
    ("m4a", "audio/mp4", Kind::Film),
    ("mp3", "audio/mpeg", Kind::Film),
    ("oga", "audio/ogg", Kind::Film),
    ("ogg", "audio/ogg", Kind::Film),
    ("opus", "audio/ogg", Kind::Film),
    ("wav", "audio/wav", Kind::Film),
    ("avi", "video/x-msvideo", Kind::Film),
    ("m4v", "video/mp4", Kind::Film),
    ("mkv", "video/x-matroska", Kind::Film),
    ("mov", "video/quicktime", Kind::Film),
    ("mp4", "video/mp4", Kind::Film),
    ("mpeg", "video/mpeg", Kind::Film),
    ("mpg", "video/mpeg", Kind::Film),
    ("ogv", "video/ogg", Kind::Film),
    ("webm", "video/webm", Kind::Film),
    ("pdf", "application/pdf", Kind::Document),
];

fn find(path: &Path) -> Option<&'static (&'static str, &'static str, Kind)> {
    let ending = path.extension()?.to_str()?;
    TYPES.iter().find(|(known, _, _)| known.eq_ignore_ascii_case(ending))
}

/// Nothing for every other file, such as a text.
pub fn find_kind(path: &Path) -> Option<Kind> {
    find(path).map(|(_, _, kind)| *kind)
}

pub(crate) fn find_type(path: &Path) -> &'static str {
    find(path).map_or("application/octet-stream", |(_, name, _)| name)
}
