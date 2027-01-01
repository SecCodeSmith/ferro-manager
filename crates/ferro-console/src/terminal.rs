//! The terminal: drawing, keys, and lending it to commands.

use std::io::{IsTerminal, Write, stdout};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ferro_common::format;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event, KeyEventKind,
};
use ratatui::crossterm::terminal::{SetTitle, disable_raw_mode, enable_raw_mode, size};
use ratatui::crossterm::{cursor, execute};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::process::{Pid, Signal, WaitOptions, kill_current_process_group, waitpid};
use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP};

use crate::app::{App, Outside};
use crate::draw;
use crate::input::clean;

pub fn run(mut app: App) -> std::io::Result<()> {
    if !std::io::stdin().is_terminal() || !stdout().is_terminal() {
        return Err(std::io::Error::other("it is not a terminal"));
    }
    let end = Arc::new(AtomicBool::new(false));
    for signal in [SIGTERM, SIGHUP] {
        signal_hook::flag::register(signal, Arc::clone(&end))?;
    }
    // These keys are meant for a command that has the terminal. Without a handler they would end
    // Ferro too. A handler, unlike ignoring, is not passed on to the command.
    for signal in [SIGINT, SIGQUIT, SIGTSTP] {
        signal_hook::flag::register(signal, Arc::new(AtomicBool::new(false)))?;
    }
    exit_after_grace_time(Arc::clone(&end));
    let mut terminal = enter_app_mode()?;
    let result = follow(&mut terminal, &mut app, &end);
    let given_back = leave_app_mode();
    result.and(given_back)
}

/// Whether the window of the terminal is still open. The library for the keys would read a closed
/// one forever.
fn is_there() -> bool {
    let stdin = std::io::stdin();
    let mut place = [PollFd::new(&stdin, PollFlags::IN)];
    let gone = PollFlags::HUP | PollFlags::ERR | PollFlags::NVAL;
    match poll(&mut place, Some(&Timespec::default())) {
        Ok(_) => !place[0].revents().intersects(gone),
        Err(_) => true,
    }
}

/// Sleeps until a key is pressed, the size changes or the time is over.
fn wait_for_input(time: Duration) {
    let stdin = std::io::stdin();
    let time = Timespec::try_from(time).unwrap_or_default();
    // A signal ends the sleep too, which is right: it can be a new size.
    let _ = poll(&mut [PollFd::new(&stdin, PollFlags::IN)], Some(&time));
}

/// Ends the app for good if it cannot close by itself after a signal. An unfinished job is cleaned
/// up at the next start then, like after a crash.
fn exit_after_grace_time(end: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        while !end.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_secs(1));
        }
        std::thread::sleep(Duration::from_secs(10));
        std::process::exit(1);
    });
}

fn enter_app_mode() -> std::io::Result<DefaultTerminal> {
    // This also gives the terminal back after a crash.
    let terminal = ratatui::try_init()?;
    execute!(stdout(), EnableMouseCapture, EnableBracketedPaste)?;
    Ok(terminal)
}

fn leave_app_mode() -> std::io::Result<()> {
    execute!(stdout(), DisableBracketedPaste, DisableMouseCapture)?;
    ratatui::try_restore()?;
    execute!(stdout(), cursor::Show)
}

/// Whether the terminal says that it knows every colour.
fn knows_all_colours() -> bool {
    std::env::var("COLORTERM").is_ok_and(|value| value == "truecolor" || value == "24bit")
}

fn follow(terminal: &mut DefaultTerminal, app: &mut App, end: &AtomicBool) -> std::io::Result<()> {
    let exact = knows_all_colours();
    let mut title = String::new();
    while !app.is_done() {
        app.update();
        if !is_there() {
            // Nobody can answer or see anything any more. The jobs still clean up.
            app.close();
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        terminal.draw(|frame| draw::draw(frame, app, exact))?;
        let now = draw::window_title(app);
        if now != title {
            execute!(stdout(), SetTitle(&now))?;
            title = now;
        }
        if !event::poll(Duration::ZERO)? {
            wait_for_input(app.poll_interval());
        }
        if is_there() && event::poll(Duration::ZERO)? {
            // Keys that are waiting already need no picture in between.
            for _ in 0..64 {
                match event::read()? {
                    Event::Key(key) if key.kind != KeyEventKind::Release => app.handle_key(key),
                    Event::Mouse(mouse) => app.handle_mouse(mouse),
                    Event::Paste(text) => app.paste(&text),
                    _ => {}
                }
                if app.is_waiting_for_terminal() || !event::poll(Duration::ZERO)? {
                    break;
                }
            }
        }
        if end.load(Ordering::Relaxed) {
            app.close();
        }
        if let Some(outside) = app.take_terminal_work() {
            leave_app_mode()?;
            let problem = match &outside {
                Outside::Run(line, folder) => run_command(line, folder),
                Outside::Look => {
                    wait_for_key("Press a key to go back to Ferro.");
                    None
                }
            };
            *terminal = enter_app_mode()?;
            // The command wrote where Ferro thinks its own picture still is.
            terminal.clear()?;
            title.clear();
            app.handle_command_end(problem);
        }
    }
    Ok(())
}

/// Runs a line in the person's shell, with the terminal for itself. So editors, `top` and
/// questions for a password work.
fn run_command(line: &str, folder: &Path) -> Option<String> {
    let shell = std::env::var_os("SHELL").filter(|shell| Path::new(shell).is_absolute());
    let mut out = stdout();
    let _ = writeln!(out, "{} $ {}", clean(&format::folder(folder)), clean(line));
    let before = place_for_output();
    let child = Command::new(shell.unwrap_or_else(|| "/bin/sh".into()))
        .arg("-c")
        .arg(line)
        .current_dir(folder)
        .env("PWD", folder)
        .spawn();
    let problem = match child {
        Ok(child) => wait(child.id()),
        Err(e) => Some(format!("did not start: {e}")),
    };
    if let Some(problem) = &problem {
        let _ = writeln!(out, "[{problem}]");
    }
    // Without output, or after a program with its own screen, there is nothing to read.
    if problem.is_some() || before.is_none() || position() != before {
        wait_for_key("Press a key to go back to Ferro. The menu Panels shows this again.");
    }
    problem.map(|problem| format!("{line} {problem}."))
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

/// Makes sure that output moves the cursor, even at the bottom of the screen.
fn place_for_output() -> Option<(u16, u16)> {
    let (_, row) = position()?;
    let (_, height) = size().ok()?;
    if row + 2 >= height {
        execute!(stdout(), ratatui::crossterm::style::Print("\n\n"), cursor::MoveUp(2)).ok()?;
    }
    position()
}

fn position() -> Option<(u16, u16)> {
    stdout().flush().ok()?;
    enable_raw_mode().ok()?;
    let position = cursor::position().ok();
    disable_raw_mode().ok()?;
    position
}

fn wait_for_key(text: &str) {
    let mut out = stdout();
    let _ = write!(out, "{text}");
    let _ = out.flush();
    if enable_raw_mode().is_ok() {
        // An error means that the terminal is gone. Then the main loop ends too.
        while let Ok(event) = event::read() {
            if matches!(event, Event::Key(key) if key.kind != KeyEventKind::Release) {
                break;
            }
        }
        let _ = disable_raw_mode();
    }
    // The hint is no part of the output.
    let _ = write!(out, "\r{}\r", " ".repeat(text.len()));
    let _ = out.flush();
}
