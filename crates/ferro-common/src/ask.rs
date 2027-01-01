//! The words of questions and messages. Both apps ask the same way.

use std::path::Path;
use std::sync::Arc;

use ferro_core::{
    Answer, FileInfo, Interrupted, JobKind, JobState, JobSummary, Kind, Plan, Question, Report,
    Status,
};
use ferro_remote::{Connection, Place, Trust};

use crate::format;
use crate::tools::archive::shown_path;
use crate::work::RunningJob;

/// What the system calls its trash.
pub const TRASH: &str = if cfg!(windows) { "the Recycle Bin" } else { "trash" };
pub const MOVE_TO_TRASH: &str =
    if cfg!(windows) { "Move to the Recycle Bin" } else { "Move to trash" };
pub const REPLACE: &str =
    if cfg!(windows) { "Replace, old to Recycle Bin" } else { "Replace, old to trash" };
pub const NO_TRASH_ON_SERVER: &str = "A server has no trash.";
pub const ONLY_CD_ON_SERVER: &str =
    "On a server only cd works. Commands can run only on this computer.";
pub const VIEW_OR_EDIT: &str =
    "Use View or Edit for a file on a server. To open it with its program, copy it here first.";
pub const SHARING_TEXT: &str = "Ferro can lend its open connections to other programs of yours on \
    this computer. If you switch it off, drives and VS Code lose their servers at once.";
pub const SHARE_SERVERS: &str = "Use servers in VS Code, as drives and in players";
pub const SHARING_IS_OFF: &str = "Sharing is off. Switch it on first: F9, S, S.";
pub const ONLY_ON_SERVER: &str = "Open a folder of a server in a panel first.";
pub const NEEDS_EXTENSION: &str = "VS Code opens folders of a server with a small extension that \
    Ferro brings along. It uses the connection of Ferro, so you do not log in again.";
pub const OPENED_IN_EDITOR: &str = "Opened in VS Code. Keep Ferro open while you work there.";
pub const DRIVE_TEXT: &str =
    "Every program can use this folder now, until you close Ferro or the connection.";
pub const NO_DRIVES: &str = "No folder is mapped.";
pub const DRIVES_GONE: &str = "The drives are unmapped.";
pub const NEEDS_DESKTOP: &str = "Pictures, videos and sounds need a desktop.";
pub const SAVED_BY_ITSELF: &str = "When you save it there, Ferro saves it on the server.";
pub const ONE_ITEM: &str = "Select one item for this.";
pub const USED_ONCE: &str = "It is used once and not saved.";
pub const STILL_RUNNING: &str =
    "Finished items stay where they are. The unfinished one is cleaned up.";

/// How a button looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Plain,
    /// The expected choice. It has the focus at first.
    Main,
    /// A choice that cannot be reversed. It never has the focus at first.
    Danger,
}

/// What a button of a question does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    Answer(Answer),
    CancelJob,
}

/// A question of a job. The first button changes nothing.
#[derive(Debug)]
pub struct Ask {
    pub title: String,
    pub text: String,
    /// What is there already and what is new, for a name that is in use.
    pub sides: Vec<[String; 4]>,
    /// The check box that uses the answer again.
    pub all: Option<&'static str>,
    pub buttons: Vec<(&'static str, Look, Reply)>,
}

pub fn describe_question(job: &dyn RunningJob, question: &Question) -> Ask {
    let place = |path: &Path| path.parent().map(format::name).unwrap_or_default();
    let skip = ("Skip", Look::Plain, Reply::Answer(Answer::Skip));
    let ask = |title: String, text: &str, buttons| Ask {
        title,
        text: text.into(),
        sides: Vec::new(),
        all: None,
        buttons,
    };
    match question {
        Question::Conflict { source, target, source_info, target_info } => {
            let folder = target.parent().unwrap_or(target);
            let ends = job.ends();
            let server = |end: Option<&'_ Place>| end.and_then(|place| place.server.clone());
            let (from, to) = (server(ends.from), server(ends.to));
            let (from, to) = (from.as_ref(), to.as_ref());
            let place = place_name(to, folder);
            let mut buttons =
                vec![skip, ("Keep both", Look::Plain, Reply::Answer(Answer::KeepBoth))];
            if ends.have_trash() {
                let replace = Reply::Answer(Answer::Overwrite);
                buttons.push((REPLACE, Look::Main, replace));
            } else if source_info.kind == Kind::File && target_info.kind == Kind::File {
                // No trash is used here, so the old file is really gone.
                let replace = Reply::Answer(Answer::ReplacePermanently);
                buttons.push(("Replace permanently", Look::Danger, replace));
            }
            Ask {
                title: format!("{place} already has {}", format::name(target)),
                text: "Which one do you want to have there?".into(),
                sides: vec![
                    describe_side("Already there", target, target_info, source_info, to),
                    describe_side("New", source, source_info, target_info, from),
                ],
                all: Some("Do the same for all following conflicts"),
                buttons,
            }
        }
        Question::DiskFull(path) => ask(
            format!("{} is full", place(path)),
            &format!(
                "The job is paused at {}. Free some space, then continue.",
                format::name(path)
            ),
            vec![
                ("Cancel job", Look::Plain, Reply::CancelJob),
                ("Continue", Look::Main, Reply::Answer(Answer::Retry)),
            ],
        ),
        Question::SourceChanged(path) => ask(
            format!("{} changed while it was copied", format::name(path)),
            "The unfinished copy was removed. You can copy the new version.",
            vec![skip, ("Copy again", Look::Main, Reply::Answer(Answer::Retry))],
        ),
        Question::TrashUnavailable(path) => ask(
            format!("{} cannot be moved to {TRASH}", format::name(path)),
            "If you replace it, the old file is gone and undo cannot bring it back.",
            vec![
                skip,
                ("Replace permanently", Look::Danger, Reply::Answer(Answer::ReplacePermanently)),
            ],
        ),
        Question::NoSafeRename(path) => Ask {
            all: Some("Do not ask again in this job"),
            ..ask(
                format!("{} cannot protect new files completely", place(path)),
                "If another program creates a file with the same name in this very moment, that \
                 file could be lost. This is rare. Do not write to this disk with other programs \
                 until the job ends.",
                vec![skip, ("Continue", Look::Main, Reply::Answer(Answer::Proceed))],
            )
        },
    }
}

/// The home folder of a server is better known by the name of the connection.
fn place_name(server: Option<&Arc<Connection>>, path: &Path) -> String {
    match server {
        Some(server) if server.home() == path => server.profile().name.clone(),
        _ => format::name(path),
    }
}

/// The whole path, as its computer writes it.
pub fn path_text(place: &Place) -> String {
    if place.is_local() {
        shown_path(&place.path).display().to_string()
    } else {
        format::server_path(&place.path)
    }
}

/// The whole path, after the name of the connection if there is one.
pub fn place_path(place: &Place) -> String {
    match &place.server {
        Some(server) => format!("{}: {}", server.profile().name, format::server_path(&place.path)),
        None => format::folder(&place.path),
    }
}

/// The name of a target folder.
pub fn target_name(place: &Place) -> String {
    place_name(place.server.as_ref(), &place.path)
}

/// One side of a conflict: its role, size, time and place.
fn describe_side(
    role: &str,
    path: &Path,
    info: &FileInfo,
    other: &FileInfo,
    server: Option<&Arc<Connection>>,
) -> [String; 4] {
    let size = match info.kind {
        Kind::Folder => "Folder".to_string(),
        Kind::Link => "Link".to_string(),
        Kind::Special => "Special file".to_string(),
        Kind::File => format::size(info.size),
    };
    let larger = info.kind == Kind::File && other.kind == Kind::File && info.size > other.size;
    let time = format::time(info.modified);
    let folder = path.parent().unwrap_or(path);
    [
        role.to_string(),
        if larger { format!("{size}, larger") } else { size },
        if info.modified > other.modified { format!("{time}, newer") } else { time },
        match server {
            Some(server) => {
                format!("on {}, in {}", server.profile().name, format::server_path(folder))
            }
            None => format!("in {}", format::folder(folder)),
        },
    ]
}

/// What a permanent delete means. `before` is the number that was confirmed earlier.
pub fn describe_delete(chosen: usize, count: usize, before: Option<usize>) -> String {
    let text = match (chosen, count) {
        (1, 1) => "It cannot be restored.".to_string(),
        (chosen, all) if chosen == all => "They cannot be restored.".to_string(),
        _ => format!(
            "This removes {} in total, with everything inside the folders. They cannot be \
             restored.",
            format::items(count)
        ),
    };
    match before {
        Some(before) => {
            format!("The content changed. Before, there were {}. {text}", format::items(before))
        }
        None => text,
    }
}

/// Title and text for a plan that will not go well.
pub fn describe_problems(plan: &Plan) -> (String, String) {
    let text = match (plan.lacks_space(), plan.free_bytes) {
        (true, Some(free)) => format!(
            "The job needs {}, but only {} are free. It will pause when the disk is full.",
            format::size(plan.total_bytes),
            format::size(free)
        ),
        _ => String::new(),
    };
    let title = match plan.problems.len() {
        0 => "There is not enough space".to_string(),
        1 => "1 item will probably fail".to_string(),
        n => format!("{n} items will probably fail"),
    };
    (title, text)
}

/// The problems of a plan: path and reason.
pub fn problem_rows(plan: &Plan) -> impl Iterator<Item = (String, String)> {
    plan.problems.iter().map(|p| (format::folder(&p.path), format::sentence(&p.reason.to_string())))
}

/// Title and text for the items that failed.
pub fn describe_failures(failed: usize) -> (String, &'static str) {
    match failed {
        1 => ("1 item could not be processed".into(), "It is still at its original place."),
        n => (
            format!("{n} items could not be processed"),
            "They are still at their original places.",
        ),
    }
}

/// The failed items: path and reason.
pub fn failure_rows(report: &Report) -> impl Iterator<Item = (String, String)> {
    report.items.iter().filter(|item| item.status == Status::Failed).map(|item| {
        let reason = item.reason.as_ref().map(|r| format::sentence(&r.to_string()));
        (format::folder(&item.source), reason.unwrap_or_default())
    })
}

/// One line of the history: what was done, and when and how.
pub fn describe_job(job: &JobSummary) -> (String, String) {
    let what = format::names(job.sources.iter().map(std::path::PathBuf::as_path));
    let title = match job.kind {
        JobKind::Undo => "Undid an earlier job".to_string(),
        kind => format::past_tense(kind, &what, job.target.as_deref()),
    };
    let mut remark = vec![format::time(job.started)];
    match job.state {
        JobState::Running => remark.push("running".into()),
        JobState::Cancelled => remark.push("cancelled".into()),
        JobState::Interrupted => remark.push("interrupted".into()),
        JobState::Finished => {}
    }
    if job.undone {
        remark.push("undone".into());
    }
    for (count, word) in [(job.skipped, "skipped"), (job.failed, "failed")] {
        if count > 0 {
            remark.push(format!("{count} {word}"));
        }
    }
    (title, remark.join("  ·  "))
}

/// The text above the history.
pub fn history_text(empty: bool) -> &'static str {
    match empty {
        true => "Your jobs will appear here.",
        false => "Jobs of the last 30 days. Undo never overwrites newer files.",
    }
}

/// Title and text for a job that a crash stopped.
pub fn describe_interrupted(job: &Interrupted) -> (String, String) {
    let word = match job.kind {
        JobKind::Copy => "A copy",
        JobKind::Move => "A move",
        JobKind::Trash if cfg!(windows) => "Moving to the Recycle Bin",
        JobKind::Trash => "Moving to trash",
        JobKind::Delete => "A permanent delete",
        JobKind::Restore => "A restore",
        JobKind::Undo => "An undo",
        JobKind::Rename => "A rename",
        JobKind::NewFolder => "Creating a folder",
    };
    let next = job.next.as_deref().map(format::name).unwrap_or_default();
    let text = format!(
        "{} done, {} left. Next is {next}. Leftovers of the unfinished item were removed.",
        format::items(job.finished),
        job.remaining
    );
    (format!("{word} was interrupted"), text)
}

/// Title and text for the host key of a server. A known key needs no question.
pub fn describe_host(trust: &Trust, host: &str) -> Option<(String, String)> {
    match trust {
        Trust::Known => None,
        Trust::New => Some((
            format!("Is this really {host}?"),
            "You use this server for the first time. Compare the fingerprint with the one from \
             its owner. If it is different, somebody else could read your password and your files."
                .into(),
        )),
        Trust::Changed { file } => Some((
            format!("{host} is not the server you know"),
            format!(
                "Its key changed, so nothing was sent. Somebody may be pretending to be this \
                 server, or it was installed again. Ask its owner. If the new key is right, \
                 remove the old one from {} first.",
                format::folder(file)
            ),
        )),
        Trust::Revoked => Some((
            format!("The key of {host} was revoked"),
            "It is marked as no longer valid, so nothing was sent.".into(),
        )),
    }
}

/// The note for a folder on a server that Ferro does not know any more.
pub fn describe_missing_connection(name: &str) -> String {
    format!("There is no saved connection {name}. Save it again with this name to open the folder.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deleting() {
        assert_eq!(describe_delete(1, 1, None), "It cannot be restored.");
        assert_eq!(describe_delete(2, 2, None), "They cannot be restored.");
        assert!(describe_delete(1, 9, None).starts_with("This removes 9 items in total"));
        assert!(
            describe_delete(1, 9, Some(8)).starts_with("The content changed. Before, there were 8")
        );
    }

    #[test]
    fn host_keys() {
        assert!(describe_host(&Trust::Known, "x").is_none());
        assert!(
            describe_host(&Trust::New, "x").is_some_and(|(title, _)| title == "Is this really x?")
        );
        assert!(
            describe_host(&Trust::Revoked, "x")
                .is_some_and(|(_, text)| text.contains("nothing was"))
        );
    }
}
