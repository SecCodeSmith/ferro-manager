//! Text for people: sizes, times and sentences about jobs.

use std::cmp::Ordering;
use std::path::{MAIN_SEPARATOR, Path};
use std::time::{Duration, SystemTime};

use ferro_core::{JobKind, Outcome, Report};

use crate::ask::TRASH;
use crate::tools::archive::shown_path;

/// `1536` becomes `1.5 KB`. One kilobyte is 1,024 bytes, as in most file managers.
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["KB", "MB", "GB", "TB", "PB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 999.5 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value < 9.95 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.0} {}", UNITS[unit])
    }
}

/// Local date and time without seconds.
pub fn time(time: SystemTime) -> String {
    let zone = jiff::tz::TimeZone::system();
    let moment = jiff::Timestamp::try_from(time).map(|time| time.to_zoned_datetime(zone));
    let Ok(time) = moment else { return String::new() };
    let (year, month, day) = (time.year(), time.month(), time.day());
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}", time.hour(), time.minute())
}

/// A rough duration, because an exact one would be a lie.
pub fn time_left(left: Duration) -> String {
    match left.as_secs() {
        0..=4 => "a few seconds left".into(),
        s @ 5..=59 => format!("about {} s left", s.div_ceil(5) * 5),
        s @ 60..=3599 => format!("about {} min left", s.div_ceil(60)),
        s => format!("about {} h left", s.div_ceil(3600)),
    }
}

pub fn items(count: usize) -> String {
    if count == 1 { "1 item".into() } else { format!("{count} items") }
}

pub fn name(path: &Path) -> String {
    match path.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => path.to_string_lossy().into_owned(),
    }
}

/// One name, or the number of names.
pub fn names<'a>(paths: impl ExactSizeIterator<Item = &'a Path>) -> String {
    let count = paths.len();
    let mut paths = paths;
    match (count, paths.next()) {
        (1, Some(path)) => name(path),
        _ => items(count),
    }
}

/// What a running job does: `Copying report.pdf to Backup`.
pub fn describe_running_job(kind: JobKind, what: &str, target: Option<&Path>) -> String {
    let to = target.map(|path| format!(" to {}", name(path))).unwrap_or_default();
    match kind {
        JobKind::Copy => format!("Copying {what}{to}"),
        JobKind::Move => format!("Moving {what}{to}"),
        JobKind::Trash => format!("Moving {what} to {TRASH}"),
        JobKind::Delete => format!("Deleting {what} permanently"),
        JobKind::Restore => format!("Restoring {what}"),
        JobKind::Undo => "Undoing the last job".into(),
        JobKind::Rename => format!("Renaming {what}{to}"),
        JobKind::NewFolder => format!("Creating the folder {what}"),
    }
}

/// What an ended job did: `Copied report.pdf to Backup`.
pub fn past_tense(kind: JobKind, what: &str, target: Option<&Path>) -> String {
    let to = target.map(|path| format!(" to {}", name(path))).unwrap_or_default();
    match kind {
        JobKind::Copy => format!("Copied {what}{to}"),
        JobKind::Move => format!("Moved {what}{to}"),
        JobKind::Trash => format!("Moved {what} to {TRASH}"),
        JobKind::Delete => format!("Deleted {what} permanently"),
        JobKind::Restore => format!("Restored {what}"),
        JobKind::Undo => "Undone".into(),
        JobKind::Rename => format!("Renamed {what}{to}"),
        JobKind::NewFolder => format!("Created the folder {what}"),
    }
}

/// The message at the end of a job.
pub fn describe_ended_job(
    kind: JobKind,
    what: &str,
    target: Option<&Path>,
    report: &Report,
) -> String {
    let (done, all) = (report.done(), report.items.len());
    match &report.outcome {
        Outcome::Cancelled => format!("Cancelled. {done} of {} done.", items(all)),
        Outcome::Stopped(error) => format!("The job stopped: {error}"),
        Outcome::Finished if done == all => format!("{}.", past_tense(kind, what, target)),
        Outcome::Finished if done == 0 => match kind {
            JobKind::Undo => "Nothing was undone.".into(),
            _ => "Nothing was changed.".into(),
        },
        Outcome::Finished => {
            let left = [(report.skipped(), "skipped"), (report.failed(), "failed")]
                .iter()
                .filter(|(count, _)| *count > 0)
                .map(|(count, word)| format!("{count} {word}"))
                .collect::<Vec<_>>()
                .join(", ");
            let part = format!("{done} of {}", items(all));
            format!("{}. {left}.", past_tense(kind, &part, target))
        }
    }
}

/// A folder for people: `~/Backup`. Inside an archive it is the path of the archive.
pub fn folder(path: &Path) -> String {
    let path = &shown_path(path);
    match path.strip_prefix(crate::home()) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~{MAIN_SEPARATOR}{}", rest.to_string_lossy()),
        Err(_) => path.to_string_lossy().into_owned(),
    }
}

/// A path on a server. Servers write `/`, also if Ferro runs on Windows.
pub fn server_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) { text.replace('\\', "/") } else { text.into_owned() }
}

/// Library messages start with a small letter and have no full stop.
pub fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    // The first word can be an address, which keeps its letters.
    let address =
        text.split(' ').next().is_some_and(|word| word.trim_end_matches(':').contains('.'));
    let first = chars.next().map_or_else(String::new, |c| match address {
        true => c.to_string(),
        false => c.to_uppercase().to_string(),
    });
    let end = if text.ends_with(['.', '?', '!']) { "" } else { "." };
    format!("{first}{}{end}", chars.as_str())
}

/// Compares names like a person: `file 2` is before `file 10`, and case does not matter.
pub fn compare_names(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let number = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut digits = String::new();
                    while let Some(digit) = it.next_if(char::is_ascii_digit) {
                        digits.push(digit);
                    }
                    let digits = digits.trim_start_matches('0').to_string();
                    (digits.len(), digits)
                };
                let order = number(&mut x).cmp(&number(&mut y));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(p), Some(q)) => {
                let order = p.to_lowercase().cmp(q.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                x.next();
                y.next();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_short() {
        let shown = [0, 1023, 1024, 1536, 10 << 10, 1023 << 10, 5 << 30].map(size);
        assert_eq!(shown, ["0 B", "1023 B", "1.0 KB", "1.5 KB", "10 KB", "1.0 MB", "5.0 GB"]);
    }

    /// Scenario: Numbers in names
    #[test]
    fn numbers_in_names() {
        let mut names = ["file 10", "File 2", "b", "a", "file 02", "file"];
        names.sort_by(|a, b| compare_names(a, b));
        assert_eq!(names, ["a", "b", "file", "File 2", "file 02", "file 10"]);
    }

    #[test]
    fn sentences() {
        let target = Some(Path::new("/media/USB stick"));
        assert_eq!(past_tense(JobKind::Copy, "a.txt", target), "Copied a.txt to USB stick");
        assert_eq!(sentence("the disk is full"), "The disk is full.");
        assert_eq!(sentence("example.org cannot be reached"), "example.org cannot be reached.");
        assert_eq!(names([Path::new("/x/a.txt")].into_iter()), "a.txt");
        assert_eq!(names([Path::new("a"), Path::new("b")].into_iter()), "2 items");
        assert_eq!(time_left(Duration::from_secs(61)), "about 2 min left");
    }
}
