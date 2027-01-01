use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::signal::windows as signals;
use winapi_util::console::{mode, set_mode};
use winsafe::GetComputerName;

use crate::draw::Abilities;

mod events;

pub use events::Events;
pub use ferro_common::disks::list_disks;

/// Folders in a path end with this.
pub const SEPARATORS: &[char] = &['\\', '/'];
/// The folder above `C:\` is the list of disks.
pub const HAS_DISKS_ABOVE: bool = true;

// ----- The terminal -----

/// Notices when Ferro has to close: the window is closed, or the person logs out. Windows waits
/// some seconds then, so that the jobs can clean up.
pub fn watch_end(end: &Arc<AtomicBool>) -> std::io::Result<()> {
    // These keys are meant for a command that has the terminal. Without this they would end Ferro
    // too.
    let ignored = (signals::ctrl_c()?, signals::ctrl_break()?);
    let mut close = signals::ctrl_close()?;
    let mut log_off = signals::ctrl_logoff()?;
    let mut shut_down = signals::ctrl_shutdown()?;
    let runtime = tokio::runtime::Builder::new_current_thread().build()?;
    let end = Arc::clone(end);
    std::thread::spawn(move || {
        let _ignored = ignored;
        runtime.block_on(std::future::poll_fn(|context| {
            let ends = [
                close.poll_recv(context),
                log_off.poll_recv(context),
                shut_down.poll_recv(context),
            ];
            ends.into_iter().find(|end| end.is_ready()).unwrap_or(std::task::Poll::Pending)
        }));
        end.store(true, Ordering::Relaxed);
        // The keys stay ignored until Ferro has ended.
        loop {
            std::thread::park();
        }
    });
    Ok(())
}

/// Whether the window of the terminal is still open. After this, writing could fail.
pub fn is_there(end: &AtomicBool) -> bool {
    !end.load(Ordering::Relaxed)
}

const ENABLE_PROCESSED_OUTPUT: u32 = 1;
const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 4;

/// The settings that the console had before Ferro used it. Commands and the shell rely on them.
#[derive(Clone, Copy)]
struct Modes {
    keys: Option<u32>,
    screen: Option<u32>,
}

impl Modes {
    fn give_back(self) {
        if let Some(screen) = self.screen {
            let _ = set_mode(std::io::stdout(), screen);
        }
        self.give_back_keys();
    }

    fn give_back_keys(self) {
        if let Some(keys) = self.keys {
            let _ = set_mode(std::io::stdin(), keys);
        }
    }
}

/// The console of Ferro. At the end and after a crash it is as it was before.
pub struct Console(Modes);

impl Console {
    pub fn open() -> std::io::Result<Self> {
        let modes =
            Modes { keys: mode(std::io::stdin()).ok(), screen: mode(std::io::stdout()).ok() };
        let report = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            modes.give_back();
            report(info);
        }));
        let console = Self(modes);
        console.prepare();
        if mode(std::io::stdout())? & ENABLE_VIRTUAL_TERMINAL_PROCESSING == 0 {
            let text = "the console is in its legacy mode. Switch that off in its properties, or \
                        use Windows Terminal";
            return Err(std::io::Error::other(text));
        }
        Ok(console)
    }

    /// Commands can switch off what Ferro needs for drawing, and the library looks only once.
    pub fn prepare(&self) {
        if let Ok(now) = mode(std::io::stdout()) {
            let needed = ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING;
            let _ = set_mode(std::io::stdout(), now | needed);
        }
    }

    pub fn give_back_keys(&self) {
        self.0.give_back_keys();
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        self.0.give_back();
    }
}

pub fn read_abilities() -> Abilities {
    // Every console of Windows 10 knows all colours. The letters of the old window, Consolas and
    // Lucida Console, have neither round corners nor a tick.
    let is_new = std::env::var_os("WT_SESSION").is_some();
    Abilities {
        exact_colours: true, round_corners: is_new, tick: if is_new { "✓" } else { "√" }
    }
}

/// Runs a command in the terminal until it ends. Returns how it ended, if it did not end well.
pub fn run(command: &mut Command) -> std::io::Result<Option<String>> {
    command.status().map(ferro_common::shell::problem)
}

// ----- Files and programs -----

/// The whole path of a folder that was given at the start. Like in the Explorer, links stay links.
pub fn find_folder(path: &Path) -> Option<PathBuf> {
    std::path::absolute(path).ok().filter(|path| path.exists())
}

/// Whether programs with windows can be started. Nobody would see them in a session with SSH.
pub fn has_desktop() -> bool {
    std::env::var_os("SSH_CONNECTION").is_none()
}

/// Gives a file to its program. Returns whether that was possible.
pub fn open_with_desktop(path: &Path) -> bool {
    opener::open(path).is_ok()
}

/// The line that opens a copy of a file from a server. Ferro has to know when it is closed, but
/// the Notepad of Windows 11 can say that it has ended while its window is open. With a text on
/// the screen, Ferro waits for a key.
pub fn write_line_for_copy(program: &str, file: &str) -> String {
    let line = format!("{program} {file}");
    match program.to_lowercase().contains("notepad") {
        true => format!("{line}& echo First save and close the file in Notepad."),
        false => line,
    }
}

/// How a person writes the path of an SSH key in the shell.
pub fn write_key_path(path: &Path) -> String {
    ferro_common::shell::quote_word(&path.to_string_lossy())
}

/// The name of the person on this computer.
pub fn read_user_name() -> String {
    std::env::var("USERNAME").unwrap_or_default()
}

pub fn read_host_name() -> String {
    GetComputerName().unwrap_or_default()
}
