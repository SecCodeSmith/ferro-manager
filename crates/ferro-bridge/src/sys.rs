//! What differs between Linux and Windows.

use std::fs::File;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(unix)]
#[path = "sys/unix.rs"]
mod system;
#[cfg(windows)]
#[path = "sys/windows.rs"]
mod system;

pub use system::*;

/// A drive of the system.
#[derive(Debug, Clone)]
pub struct Mount {
    /// Where its files are.
    pub place: PathBuf,
    way: Way,
}

/// Runs a program without a window, and returns what it printed. It must not run longer than
/// `limit`. An error is a text for the person.
pub fn run(mut command: Command, limit: Duration) -> Result<String, String> {
    let program = Path::new(command.get_program()).display().to_string();
    let fail = |e: std::io::Error| format!("{program} did not start: {e}");
    // With a pipe Ferro would also wait for programs that this one leaves running.
    let mut output = create_passing_file(&std::env::temp_dir()).map_err(fail)?;
    let for_child = |file: &File| file.try_clone().map(Stdio::from);
    command.stdin(Stdio::null());
    command.stdout(for_child(&output).map_err(fail)?);
    command.stderr(for_child(&output).map_err(fail)?);
    hide_window(&mut command);
    let mut child = command.spawn().map_err(fail)?;
    let start = Instant::now();
    let status = loop {
        match child.try_wait().map_err(fail)? {
            Some(status) => break status,
            None if start.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} did not answer"));
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    let mut bytes = Vec::new();
    output.rewind().and_then(|()| output.read_to_end(&mut bytes)).map_err(fail)?;
    let text = String::from_utf8_lossy(&bytes).trim().to_string();
    match status.success() {
        true => Ok(text),
        false if text.is_empty() => Err(format!("{program} failed")),
        false => Err(text),
    }
}
