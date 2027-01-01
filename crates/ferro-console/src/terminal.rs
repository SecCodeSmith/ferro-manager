//! The terminal: drawing, keys, and lending it to commands.

use std::io::{IsTerminal, Write, stdout};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ferro_common::{format, shell};
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
    EnableFocusChange, EnableMouseCapture, Event, KeyEventKind,
};
use ratatui::crossterm::terminal::{SetTitle, disable_raw_mode, enable_raw_mode, size};
use ratatui::crossterm::{cursor, execute};

use crate::app::{App, Outside};
use crate::draw;
use crate::input::clean;
use crate::sys::{self, Console, Events};

pub fn run(mut app: App) -> std::io::Result<()> {
    if !std::io::stdin().is_terminal() || !stdout().is_terminal() {
        return Err(std::io::Error::other("it is not a terminal"));
    }
    let end = Arc::new(AtomicBool::new(false));
    sys::watch_end(&end)?;
    exit_after_grace_time(Arc::clone(&end));
    let console = Console::open()?;
    let mut terminal = enter_app_mode(&console)?;
    let result = follow(&mut terminal, &mut app, &console, &end);
    let given_back = leave_app_mode(&console);
    result.and(given_back)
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

fn enter_app_mode(console: &Console) -> std::io::Result<DefaultTerminal> {
    console.prepare();
    // This also gives the terminal back after a crash.
    let terminal = ratatui::try_init()?;
    execute!(stdout(), EnableMouseCapture, EnableBracketedPaste, EnableFocusChange)?;
    Ok(terminal)
}

fn leave_app_mode(console: &Console) -> std::io::Result<()> {
    execute!(stdout(), DisableFocusChange, DisableBracketedPaste, DisableMouseCapture)?;
    ratatui::try_restore()?;
    execute!(stdout(), cursor::Show)?;
    console.give_back_keys();
    Ok(())
}

fn follow(
    terminal: &mut DefaultTerminal,
    app: &mut App,
    console: &Console,
    end: &AtomicBool,
) -> std::io::Result<()> {
    let (abilities, mut events) = (sys::read_abilities(), Events::new());
    let mut title = String::new();
    app.look_at_system_colours();
    while !app.is_done() {
        app.update();
        if !sys::is_there(end) {
            // Nobody can answer or see anything any more. The jobs still clean up.
            app.close();
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        terminal.draw(|frame| draw::draw(frame, app, &abilities))?;
        let now = draw::window_title(app);
        if now != title {
            execute!(stdout(), SetTitle(&now))?;
            title = now;
        }
        if !events.is_ready()? {
            events.wait(app.poll_interval())?;
        }
        if sys::is_there(end) {
            // Keys that are waiting already need no picture in between.
            for _ in 0..64 {
                let Some(event) = events.next()? else { break };
                match event {
                    Event::Key(key) if key.kind != KeyEventKind::Release => app.handle_key(key),
                    Event::Mouse(mouse) => app.handle_mouse(mouse),
                    Event::Paste(text) => app.paste(&text),
                    // The colours are changed in another window.
                    Event::FocusGained => app.look_at_system_colours(),
                    _ => {}
                }
                if app.is_waiting_for_terminal() {
                    break;
                }
            }
        }
        if end.load(Ordering::Relaxed) {
            app.close();
        }
        if let Some(outside) = app.take_terminal_work() {
            events.forget();
            leave_app_mode(console)?;
            let problem = match &outside {
                Outside::Run(line, folder) => run_command(line, folder, console),
                Outside::Look => {
                    wait_for_key("Press a key to go back to Ferro.");
                    None
                }
            };
            *terminal = enter_app_mode(console)?;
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
fn run_command(line: &str, folder: &Path, console: &Console) -> Option<String> {
    let mut out = stdout();
    let _ = writeln!(out, "{} $ {}", clean(&format::folder(folder)), clean(line));
    let before = place_for_output();
    let ended = shell::build_command(line, folder).and_then(|mut command| sys::run(&mut command));
    let problem = ended.unwrap_or_else(|e| Some(format!("did not start: {e}")));
    console.prepare();
    if let Some(problem) = &problem {
        let _ = writeln!(out, "[{problem}]");
    }
    // Without output, or after a program with its own screen, there is nothing to read.
    if problem.is_some() || before.is_none() || position() != before {
        wait_for_key("Press a key to go back to Ferro. The menu Panels shows this again.");
    }
    problem.map(|problem| format!("{line} {problem}."))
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
