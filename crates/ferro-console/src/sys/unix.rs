use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use ratatui::crossterm::event::{self, Event};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::process::{Pid, Signal, WaitOptions, kill_current_process_group, waitpid};
use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP};

use crate::draw::Abilities;

/// Folders in a path end with this.
pub const SEPARATORS: &[char] = &['/'];
/// Everything is below one root folder.
pub const HAS_DISKS_ABOVE: bool = false;

// ----- The terminal -----

/// Notices when Ferro has to close.
pub fn watch_end(end: &Arc<AtomicBool>) -> std::io::Result<()> {
    for signal in [SIGTERM, SIGHUP] {
        signal_hook::flag::register(signal, Arc::clone(end))?;
    }
    // These keys are meant for a command that has the terminal. Without a handler they would end
    // Ferro too. A handler, unlike ignoring, is not passed on to the command.
    for signal in [SIGINT, SIGQUIT, SIGTSTP] {
        signal_hook::flag::register(signal, Arc::new(AtomicBool::new(false)))?;
    }
    Ok(())
}

/// Whether the window of the terminal is still open. The library for the keys would read a closed
/// one forever.
pub fn is_there(_end: &AtomicBool) -> bool {
    let stdin = std::io::stdin();
    let mut place = [PollFd::new(&stdin, PollFlags::IN)];
    let gone = PollFlags::HUP | PollFlags::ERR | PollFlags::NVAL;
    match poll(&mut place, Some(&Timespec::default())) {
        Ok(_) => !place[0].revents().intersects(gone),
        Err(_) => true,
    }
}

/// Only a console of Windows has settings that the library for the terminal does not restore.
pub struct Console;

impl Console {
    pub fn open() -> std::io::Result<Self> {
        Ok(Self)
    }
    pub fn prepare(&self) {}
    pub fn give_back_keys(&self) {}
}

/// Keys, the mouse and pasted text.
pub struct Events;

impl Events {
    pub fn new() -> Self {
        Self
    }

    pub fn is_ready(&mut self) -> std::io::Result<bool> {
        event::poll(Duration::ZERO)
    }

    /// Sleeps until a key is pressed, the size changes or the time is over.
    pub fn wait(&mut self, time: Duration) -> std::io::Result<()> {
        let stdin = std::io::stdin();
        let time = Timespec::try_from(time).unwrap_or_default();
        // A signal ends the sleep too, which is right: it can be a new size.
        let _ = poll(&mut [PollFd::new(&stdin, PollFlags::IN)], Some(&time));
        Ok(())
    }

    /// The next one, if it is there already.
    pub fn next(&mut self) -> std::io::Result<Option<Event>> {
        if self.is_ready()? { event::read().map(Some) } else { Ok(None) }
    }

    /// Keys that were pressed for a command stay in the terminal, where it finds them.
    pub fn forget(&mut self) {}
}

pub fn read_abilities() -> Abilities {
    // Terminals say here that they know every colour.
    let exact = std::env::var("COLORTERM").is_ok_and(|it| it == "truecolor" || it == "24bit");
    // Simple terminals often have no round corners in their letters.
    Abilities { exact_colours: exact, round_corners: exact, tick: "✓" }
}

/// Runs a command in the terminal until it ends. Returns how it ended, if it did not end well.
pub fn run(command: &mut Command) -> std::io::Result<Option<String>> {
    command.spawn().map(|child| wait(child.id()))
}

/// Waits for the end of a command.
fn wait(id: u32) -> Option<String> {
    let pid = i32::try_from(id).ok().and_then(Pid::from_raw)?;
    loop {
        match waitpid(Some(pid), WaitOptions::UNTRACED) {
            // There is no list of stopped programs here, so Ctrl+Z must not leave one behind.
            Ok(Some((_, status))) if status.stopped() => {
                let _ = kill_current_process_group(Signal::CONT);
            }
            Ok(Some((_, status))) => {
                return match (status.exit_status(), status.terminating_signal()) {
                    (Some(0), _) => None,
                    (Some(code), _) => Some(format!("ended with error {code}")),
                    (_, Some(_)) => Some("was stopped".into()),
                    _ => Some("ended".into()),
                };
            }
            Ok(None) | Err(rustix::io::Errno::INTR) => {}
            Err(_) => return Some("ended".into()),
        }
    }
}

// ----- Files and programs -----

/// The whole path of a folder that was given at the start.
pub fn find_folder(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok()
}

/// The root and the disks that were mounted for people.
pub fn list_disks() -> Vec<(String, PathBuf)> {
    let mounts = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let mounts = parse_mounts(&mounts).into_iter();
    let mounts = mounts.map(|path| (ferro_common::format::name(&path), path));
    std::iter::once(("File system".into(), "/".into())).chain(mounts).collect()
}

/// Disks that were mounted for people, from the list of the kernel.
pub fn parse_mounts(text: &str) -> Vec<PathBuf> {
    let path = |line: &str| {
        // Spaces in names are written as numbers.
        let path = line.split(' ').nth(4)?;
        let path = path.replace("\\040", " ").replace("\\011", "\t").replace("\\134", "\\");
        let shown = ["/media/", "/run/media/", "/mnt"].iter().any(|start| path.starts_with(start));
        shown.then(|| PathBuf::from(path))
    };
    text.lines().filter_map(path).collect()
}

/// Whether programs with windows can be started.
pub fn has_desktop() -> bool {
    ["WAYLAND_DISPLAY", "DISPLAY"].iter().any(|name| std::env::var_os(name).is_some())
}

/// Gives a file to its program. Returns whether that was possible.
pub fn open_with_desktop(path: &Path) -> bool {
    let mut command = Command::new("xdg-open");
    command.arg(path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command.status().is_ok_and(|status| status.success())
}

/// The line that opens a copy of a file from a server. Ferro has to know when it is closed.
pub fn write_line_for_copy(program: &str, file: &str) -> String {
    format!("{program} {file}")
}

/// How a person writes the path of an SSH key in the shell.
pub fn write_key_path(path: &Path) -> String {
    format!("~/.ssh/{}", ferro_common::format::name(path))
}

/// The name of the person on this computer.
pub fn read_user_name() -> String {
    std::env::var("USER").or_else(|_| std::env::var("LOGNAME")).unwrap_or_default()
}

pub fn read_host_name() -> String {
    rustix::system::uname().nodename().to_string_lossy().into_owned()
}
