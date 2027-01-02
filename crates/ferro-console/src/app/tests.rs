#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::MAIN_SEPARATOR;

use ferro_common::tools::{Next, Work};
use ferro_core::{Config, Probe};
use ferro_remote::Profile;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use tempfile::TempDir;

use super::*;
use crate::draw::Abilities;
use crate::panel::Sort;
use crate::server::Server;

const ABILITIES: Abilities = Abilities { exact_colours: true, round_corners: true, tick: "✓" };

/// The app with two folders, without a real terminal.
struct Test {
    app: App,
    root: PathBuf,
    _dir: TempDir,
}

fn engine(root: &Path) -> Engine {
    Engine::open(Config {
        state_dir: root.join("state"),
        home_trash: root.join("Trash"),
        probe: Probe::default(),
    })
    .unwrap()
}

impl Test {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let root = ferro_common::arguments::find_folder(dir.path());
        for folder in ["from", "to", "from/photos"] {
            fs::create_dir(root.join(folder)).unwrap();
        }
        for (name, text) in [("a.txt", "new a"), ("b.txt", "b"), ("c.txt", "c")] {
            fs::write(root.join("from").join(name), text).unwrap();
        }
        let folders = [root.join("from"), root.join("to")];
        let app = App::new(engine(&root), &root.join("config"), root.join("ssh"), &folders);
        let mut test = Self { app, root, _dir: dir };
        test.settle();
        test
    }

    /// Waits until nothing is running any more, or a question is open.
    fn settle(&mut self) {
        let start = Instant::now();
        loop {
            self.app.update();
            let busy = self.app.waiting > 0
                || !self.app.jobs.is_empty()
                || self.app.panels.iter().any(Panel::is_reading);
            if !busy || (self.app.waiting == 0 && !self.app.dialogs.is_empty()) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "still busy");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn press(&mut self, code: KeyCode, modifiers: KeyModifiers) {
        self.app.handle_key(KeyEvent::new(code, modifiers));
        self.settle();
    }

    fn keys(&mut self, codes: &[KeyCode]) {
        codes.iter().for_each(|code| self.press(*code, KeyModifiers::NONE));
    }

    fn type_text(&mut self, text: &str) {
        text.chars().for_each(|c| self.press(KeyCode::Char(c), KeyModifiers::NONE));
    }

    /// Puts the cursor on an item of the active panel.
    fn on(&mut self, name: &str) {
        let panel = self.app.active_panel();
        let found =
            (0..panel.rows()).find(|row| panel.entry(*row).is_some_and(|e| e.shown == name));
        panel.cursor = found.unwrap_or_else(|| panic!("{name} is not there"));
    }

    fn screen_of(&mut self, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| crate::draw::draw(frame, &mut self.app, &ABILITIES)).unwrap();
        let buffer = terminal.backend().buffer();
        let line = |y| (0..width).map(|x| buffer[(x, y)].symbol()).collect::<String>();
        (0..height).map(line).collect()
    }

    fn screen(&mut self) -> String {
        self.screen_of(110, 32).join("\n")
    }

    fn title(&self) -> &str {
        self.app.dialogs.front().map_or("", |dialog| &dialog.title)
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.root.join(path)).unwrap_or_else(|_| "missing".into())
    }

    /// Reads an item in the trash by its earlier path. Windows gives the items other names there.
    fn read_trash(&self, path: &str) -> String {
        let path = self.root.join(path);
        // The trash knows the real folder, and the one of the test can have a short name.
        let real = |path: &Path| {
            path.parent().unwrap().canonicalize().unwrap().join(path.file_name().unwrap())
        };
        let entries = self.app.engine.trash(&[]);
        let entry = entries.into_iter().find(|entry| real(&entry.original) == real(&path));
        entry.map_or("missing".into(), |entry| fs::read_to_string(entry.stored).unwrap())
    }
}

/// Scenario: Copy with the keyboard
#[test]
fn copy() {
    let mut test = Test::new();
    test.on("a.txt");
    test.keys(&[KeyCode::Char(' '), KeyCode::Insert, KeyCode::F(5)]);
    assert_eq!((test.read("to/a.txt"), test.read("to/b.txt")), ("new a".into(), "b".into()));
    assert!(!test.root.join("to/c.txt").exists());
    assert!(test.screen().contains("Copied 2 items to to. Ctrl+Z undoes it."));
    assert_eq!(test.app.panels[1].entries.len(), 2);
    test.press(KeyCode::Char('z'), KeyModifiers::CONTROL);
    assert!(!test.root.join("to/a.txt").exists());
    test.keys(&[KeyCode::F(6)]);
    assert!(test.root.join("to/c.txt").exists() && !test.root.join("from/c.txt").exists());
}

/// Scenario: A name is in use
#[test]
fn conflict() {
    let mut test = Test::new();
    fs::write(test.root.join("to/a.txt"), "old").unwrap();
    test.on("a.txt");
    test.keys(&[KeyCode::F(5)]);
    assert_eq!(test.title(), "to already has a.txt");
    let screen = test.screen();
    for text in ["Already there", "New", "Keep both", ask::REPLACE, "larger"] {
        assert!(screen.contains(text), "{text}\n{screen}");
    }
    test.keys(&[KeyCode::Esc]);
    assert_eq!(test.read("to/a.txt"), "old");
    test.keys(&[KeyCode::F(5), KeyCode::Enter]);
    assert_eq!(
        (test.read("to/a.txt"), test.read_trash("to/a.txt")),
        ("new a".into(), "old".into())
    );
}

/// Scenario: The answer for all conflicts
#[test]
fn conflict_for_all() {
    let mut test = Test::new();
    for name in ["a.txt", "b.txt"] {
        fs::write(test.root.join("to").join(name), "old").unwrap();
    }
    test.on("a.txt");
    test.keys(&[KeyCode::Insert, KeyCode::Insert, KeyCode::F(5)]);
    // Up to the check box, then down to the first button, which skips.
    let check = test.app.dialogs[0].fields.len() - 1;
    test.app.dialogs[0].focus = check;
    test.keys(&[KeyCode::Char(' '), KeyCode::Tab, KeyCode::Enter]);
    assert!(test.app.dialogs.is_empty());
    assert_eq!((test.read("to/a.txt"), test.read("to/b.txt")), ("old".into(), "old".into()));
}

/// Scenario: Delete permanently
#[test]
fn delete() {
    let mut test = Test::new();
    test.on("a.txt");
    test.press(KeyCode::Delete, KeyModifiers::SHIFT);
    assert_eq!(test.title(), "Delete a.txt permanently?");
    // Enter alone must not delete.
    test.keys(&[KeyCode::Enter]);
    assert!(test.root.join("from/a.txt").exists());
    test.press(KeyCode::F(8), KeyModifiers::SHIFT);
    test.keys(&[KeyCode::Right, KeyCode::Right, KeyCode::Enter]);
    assert!(!test.root.join("from/a.txt").exists());
    assert_eq!(test.read_trash("from/a.txt"), "missing");
    test.on("b.txt");
    test.keys(&[KeyCode::F(8)]);
    assert_eq!(test.read_trash("from/b.txt"), "b");
}

/// Scenario: Menus with letters
#[test]
fn menus() {
    let mut test = Test::new();
    test.keys(&[KeyCode::F(9)]);
    let screen = test.screen();
    for text in ["Left", "Actions", "Panels", "Connections", "Settings", "Right", "SSH link…"] {
        assert!(screen.contains(text), "{text}\n{screen}");
    }
    test.type_text("ph");
    assert!(test.app.options.hidden_files && test.app.menu.is_none());
    assert!(Options::load(&test.root.join("config/settings.toml")).unwrap().hidden_files);
    // The same letters as in the desktop app: R for the right panel, then H for the link.
    test.keys(&[KeyCode::F(9)]);
    test.type_text("rh");
    assert_eq!((test.app.active, test.title()), (1, "SSH link"));
    test.keys(&[KeyCode::Enter]);
    assert!(test.app.dialogs[0].error.starts_with("Enter a host name"));
}

/// Scenario: Every entry works
#[test]
fn every_entry() {
    for menu in 0..ferro_common::menu::MENUS.len() {
        let count = Test::new().app.menu_rows(menu).len();
        for row in 0..count {
            let mut test = Test::new();
            test.app.menu = Some(OpenMenu { menu, row, choosing: false });
            test.screen();
            // An unknown action would panic here.
            test.app.choose_entry(row);
            test.settle();
            test.screen();
        }
    }
}

/// Scenario: About Ferro
#[test]
fn about() {
    let mut test = Test::new();
    test.keys(&[KeyCode::F(1)]);
    assert!(test.screen().contains("About Ferro"));
    test.keys(&[KeyCode::Esc, KeyCode::F(9)]);
    test.type_text("sa");
    assert_eq!(test.title(), ferro_common::about::title());
    assert!(test.screen().contains("MIT licence. Copyright (c)"));
    test.keys(&[KeyCode::Tab, KeyCode::Right, KeyCode::Enter]);
    assert!(test.screen().contains("Permission is hereby granted"));
    test.keys(&[KeyCode::Esc]);
    assert!(test.app.dialogs.is_empty());
}

/// Scenario: Type a command
#[test]
fn command_line() {
    let mut test = Test::new();
    test.type_text("cd photos");
    test.keys(&[KeyCode::Enter]);
    assert_eq!(test.app.panels[0].place.path, test.root.join("from/photos"));
    test.keys(&[KeyCode::Backspace]);
    assert_eq!(test.app.panels[0].entry(test.app.panels[0].cursor).unwrap().shown, "photos");
    test.type_text("cd nowhere");
    test.keys(&[KeyCode::Enter]);
    assert!(test.app.note().unwrap().starts_with("There is no folder"));
    test.keys(&[KeyCode::Esc]);
    test.type_text("wc ");
    test.on("a.txt");
    test.press(KeyCode::Enter, KeyModifiers::ALT);
    test.keys(&[KeyCode::Enter]);
    let expected = Outside::Run("wc a.txt".into(), test.root.join("from"));
    assert_eq!(test.app.take_terminal_work(), Some(expected));
    test.press(KeyCode::Char('p'), KeyModifiers::ALT);
    assert_eq!(test.app.line.text(), "wc a.txt");
}

/// Scenario: Space selects
#[test]
fn space() {
    let mut test = Test::new();
    test.on("a.txt");
    test.type_text("  ");
    assert_eq!(test.app.active_panel().selected().len(), 2);
    assert!(test.app.line.is_empty());
    // In a command it is a letter.
    test.type_text("echo a b");
    assert_eq!(test.app.line.text(), "echo a b");
    assert_eq!(test.app.active_panel().selected().len(), 2);
}

/// Scenario: Pasted text
#[test]
fn paste() {
    let mut test = Test::new();
    test.app.paste("rm -r x\nrm -r y\n");
    test.settle();
    assert_eq!(test.app.take_terminal_work(), None);
    assert_eq!(test.app.line.text(), "rm -r x rm -r y ");
}

/// Scenario: Names with control characters
#[cfg(unix)] // Windows allows no such names.
#[test]
fn control_characters() {
    let mut test = Test::new();
    let name = "evil\x1b[2J\n.txt";
    fs::write(test.root.join("from").join(name), "x").unwrap();
    test.press(KeyCode::Char('r'), KeyModifiers::CONTROL);
    test.on(name);
    assert!(test.screen().contains("evil?[2J?.txt"));
    test.press(KeyCode::Delete, KeyModifiers::SHIFT);
    let screen = test.screen();
    assert!(screen.contains("Delete evil?[2J?.txt permanently?") && !screen.contains('\x1b'));
}

/// Scenario: Small terminal
#[test]
fn sizes() {
    let mut test = Test::new();
    fs::write(test.root.join("to/a.txt"), "old").unwrap();
    test.on("a.txt");
    for step in 0..4 {
        match step {
            1 => test.app.open_menu(),
            2 => {
                test.app.menu = None;
                test.app.show_all_keys();
            }
            3 => {
                test.app.dialogs.clear();
                test.press(KeyCode::F(5), KeyModifiers::NONE);
            }
            _ => {}
        }
        for (width, height) in [(1, 1), (7, 3), (20, 8), (40, 12), (80, 24), (300, 90)] {
            test.screen_of(width, height);
        }
    }
    // In the usual size, every button of the longest question can be seen.
    let screen = test.screen_of(80, 24).join("\n");
    assert!(screen.contains("Skip") && screen.contains(ask::REPLACE), "{screen}");
}

/// Scenario: Order of the screen
#[test]
fn order() {
    let mut test = Test::new();
    test.on("photos");
    test.app.panels[0].toggle_pick(1);
    let lines = test.screen_of(110, 32);
    assert!(lines[0].contains("Left      Actions") && lines[0].ends_with(" F9 "), "{}", lines[0]);
    let [from, to] = ["from", "to"].map(|name| format!("{MAIN_SEPARATOR}{name} "));
    assert!(lines[1].contains(&from) && lines[1].contains(&to));
    let row = lines.iter().find(|line| line.contains("photos")).unwrap();
    assert!(row.contains("●/photos") && row.contains("│  Folder│"), "{row}");
    // The whole name of the item with the cursor, below the list.
    assert!(lines[28].starts_with("│ a.txt "), "{}", lines[28]);
    assert!(lines[29].contains("1 of 4 items selected"));
    assert!(lines[30].contains(" $ "));
    for key in [" 1 Help", " 5 Copy", " 6 Move", " 8 Trash", " 9 Menus", "10 Exit"] {
        assert!(lines[31].contains(key), "{}", lines[31]);
    }
    // A small terminal still shows every menu and every key.
    let lines = test.screen_of(80, 24);
    assert!(lines[0].contains("Right") && lines[23].contains("10 Exit"));
}

/// Scenario: Close during a job
#[test]
fn close() {
    let mut test = Test::new();
    fs::write(test.root.join("to/a.txt"), "old").unwrap();
    test.on("a.txt");
    test.keys(&[KeyCode::F(5)]);
    test.app.dialogs.clear();
    test.app.request_exit();
    assert_eq!(test.title(), "A job is still running");
    test.keys(&[KeyCode::Right, KeyCode::Enter]);
    test.settle();
    assert!(test.app.is_done());
    assert_eq!(test.read("to/a.txt"), "old");
}

/// Scenario: Changes of other programs
#[test]
fn watching() {
    let mut test = Test::new();
    test.on("b.txt");
    // Coarse clocks could give both changes the same time.
    std::thread::sleep(Duration::from_millis(20));
    fs::write(test.root.join("from/aa.txt"), "x").unwrap();
    test.app.panels[0].refresh_if_changed();
    test.settle();
    let panel = test.app.active_panel();
    assert_eq!(panel.entries.len(), 5);
    assert_eq!(panel.entry(panel.cursor).unwrap().shown, "b.txt");
}

/// Scenario: Use the mouse
#[test]
fn mouse() {
    let mut test = Test::new();
    test.screen();
    let place = |test: &Test, wanted: Hit| {
        let (area, _) = test.app.hits.iter().find(|(_, hit)| *hit == wanted).unwrap();
        (area.x + 1, area.y)
    };
    let click = |test: &mut Test, (column, row)| {
        let kind = MouseEventKind::Down(MouseButton::Left);
        test.app.handle_mouse(MouseEvent { kind, column, row, modifiers: KeyModifiers::NONE });
        test.settle();
    };
    let folder = place(&test, Hit::Row(0, 1));
    click(&mut test, folder);
    assert_eq!(test.app.panels[0].cursor, 1);
    click(&mut test, folder);
    assert_eq!(test.app.panels[0].place.path, test.root.join("from/photos"));
    let menu = place(&test, Hit::Menu(1));
    click(&mut test, menu);
    assert_eq!(test.app.menu.as_ref().unwrap().menu, 1);
    test.screen();
    let row = test.app.menu_rows(1).iter().position(|row| row.command == "history").unwrap();
    let history = place(&test, Hit::Entry(row));
    click(&mut test, history);
    assert_eq!(test.title(), "History");
}

#[cfg(unix)]
#[test]
fn mounted_disks() {
    let text = "36 35 98:0 / / rw - ext4 /dev/sda1 rw\n\
                40 35 98:0 / /media/anna/USB\\040stick rw - vfat /dev/sdb1 rw\n";
    assert_eq!(crate::sys::parse_mounts(text), [PathBuf::from("/media/anna/USB stick")]);
}

/// Scenario: Changing a key in the window
#[test]
fn changed_keys() {
    let mut test = Test::new();
    test.keys(&[KeyCode::F(9), KeyCode::Char('s'), KeyCode::Char('y')]);
    assert_eq!(test.app.dialogs[0].title, "Change keys");
    test.app.show_bindings("copy");
    test.keys(&[KeyCode::Enter]);
    // A key in use is refused, and the window waits for another one.
    test.keys(&[KeyCode::F(6)]);
    assert!(test.app.dialogs[0].error.contains("Move to other panel"));
    test.press(KeyCode::Char('d'), KeyModifiers::CONTROL);
    test.app.dialogs.clear();

    test.on("a.txt");
    test.keys(&[KeyCode::F(5)]);
    assert!(!test.root.join("to/a.txt").exists());
    test.press(KeyCode::Char('d'), KeyModifiers::CONTROL);
    assert!(test.root.join("to/a.txt").exists());

    // The next start and the menus know the key too.
    let saved = Options::load(&test.root.join("config/settings.toml")).unwrap();
    assert_eq!(saved.keys["copy"], ["Ctrl+D"]);
    assert_eq!(test.app.menu_rows(1)[0].key, "Ctrl+D");
}

/// Scenario: Keys while writing
#[test]
fn keys_while_writing() {
    let mut test = Test::new();
    test.on("a.txt");
    test.type_text("ls");
    test.keys(&[KeyCode::Home, KeyCode::Delete]);
    assert_eq!(test.app.line.text(), "s");
    assert!(test.root.join("from/a.txt").exists());
}

/// Scenario: Rename with the keyboard
#[test]
fn rename() {
    let mut test = Test::new();
    test.on("a.txt");
    test.keys(&[KeyCode::F(2)]);
    assert_eq!(test.title(), "Rename a.txt");
    // A name in use keeps the form and what was written.
    test.keys(&[KeyCode::Home, KeyCode::Delete]);
    test.type_text("b");
    test.keys(&[KeyCode::Enter]);
    assert_eq!(test.app.dialogs[0].error, "The name “b.txt” is already in use here.");
    assert_eq!(test.app.dialogs[0].value(0), "b.txt");
    test.keys(&[KeyCode::Home]);
    test.type_text("z");
    test.keys(&[KeyCode::Enter]);
    assert_eq!((test.read("from/zb.txt"), test.read("from/b.txt")), ("new a".into(), "b".into()));
    assert!(test.screen().contains("Renamed a.txt to zb.txt. Ctrl+Z undoes it."));
    assert_eq!(test.app.active_panel().selected(), [test.root.join("from/zb.txt")]);
    test.press(KeyCode::Char('z'), KeyModifiers::CONTROL);
    assert_eq!(test.read("from/a.txt"), "new a");
}

/// Selects everything in the active panel and writes a pattern for new names.
fn write_pattern(test: &mut Test, pattern: &str) {
    test.app.active_panel().picked.clear();
    test.app.active_panel().pick_all();
    test.keys(&[KeyCode::F(2), KeyCode::Backspace]);
    test.type_text(pattern);
    test.keys(&[KeyCode::Enter]);
}

/// Scenario: Names with the keyboard for several items
#[test]
fn rename_many() {
    let mut test = Test::new();
    test.on("a.txt");
    test.keys(&[KeyCode::Insert, KeyCode::Insert, KeyCode::F(2)]);
    assert_eq!(test.title(), "Rename 2 items");
    // A name in use keeps the form and what was written.
    test.keys(&[KeyCode::Backspace]);
    test.type_text("c");
    test.keys(&[KeyCode::Enter]);
    assert_eq!(test.app.dialogs[0].error, "Two items would get the name “c.txt”.");
    test.type_text(" ##");
    test.keys(&[KeyCode::Enter]);
    assert_eq!(test.title(), "Rename 2 items?");
    assert!(test.screen().contains("→ c 02.txt"));
    assert_eq!(test.read("from/a.txt"), "new a");
    test.keys(&[KeyCode::Enter]);
    assert_eq!(
        (test.read("from/c 01.txt"), test.read("from/c 02.txt")),
        ("new a".into(), "b".into())
    );
    assert!(test.screen().contains("Renamed 2 items. Ctrl+Z undoes it."), "{}", test.screen());
    let from = test.root.join("from");
    assert_eq!(test.app.active_panel().selected(), [from.join("c 01.txt"), from.join("c 02.txt")]);
    test.press(KeyCode::Char('z'), KeyModifiers::CONTROL);
    assert_eq!((test.read("from/a.txt"), test.read("from/b.txt")), ("new a".into(), "b".into()));
    test.press(KeyCode::Char('j'), KeyModifiers::CONTROL);
    assert!(test.screen().contains("Renamed 2 items "));
}

/// Scenario: New folder with the keyboard
#[test]
fn new_folder() {
    let mut test = Test::new();
    test.keys(&[KeyCode::F(7), KeyCode::Enter]);
    assert!(test.app.dialogs[0].error.contains("cannot be a name"));
    test.type_text("My work");
    test.keys(&[KeyCode::Enter]);
    assert!(test.root.join("from/My work").is_dir());
    assert!(test.screen().contains("Created the folder My work. Ctrl+Z undoes it."));
    assert_eq!(test.app.active_panel().selected(), [test.root.join("from/My work")]);
    test.press(KeyCode::Char('z'), KeyModifiers::CONTROL);
    assert!(!test.root.join("from/My work").exists());
}

/// Scenario: Several items are selected
#[test]
fn one_item_only() {
    for key in [KeyCode::F(3), KeyCode::F(4)] {
        let mut test = Test::new();
        test.on("a.txt");
        test.keys(&[KeyCode::Insert, KeyCode::Insert, key]);
        assert!(test.app.dialogs.is_empty() && test.app.outside.is_none());
        assert_eq!(test.app.note(), Some(ask::ONE_ITEM));
    }
}

/// Scenario: View in the terminal
/// Scenario: Edit in the terminal
#[test]
fn view_and_edit() {
    let mut test = Test::new();
    fs::rename(test.root.join("from/a.txt"), test.root.join("from/a b.txt")).unwrap();
    test.press(KeyCode::Char('r'), KeyModifiers::CONTROL);
    test.on("a b.txt");
    test.app.show_file(Some("my-viewer -x".into()), "");
    let (folder, file) = (test.root.join("from"), test.root.join("from").join("a b.txt"));
    let quote = if cfg!(windows) { '"' } else { '\'' };
    let line = format!("my-viewer -x {quote}{}{quote}", file.display());
    assert_eq!(test.app.take_terminal_work(), Some(Outside::Run(line, folder)));
    test.app.show_file(None, "nothing found");
    assert_eq!(test.app.note(), Some("nothing found"));
    test.on("photos");
    test.keys(&[KeyCode::F(4)]);
    assert_eq!(test.app.take_terminal_work(), None);
    assert_eq!(test.app.note(), Some("photos is a folder. Enter opens it."));
}

/// The app with the home folder of a server in its first panel.
fn on_server() -> (Test, Server) {
    let (mut test, server) = (Test::new(), Server::start());
    fs::write(server.path("home/a.conf"), "old").unwrap();
    fs::create_dir(server.path("home/folder")).unwrap();
    test.app.use_connection(server.open());
    test.settle();
    (test, server)
}

/// Scenario: Saved connection at the start
/// Scenario: New address at the start
#[test]
fn server_at_the_start() {
    let (mut test, server) = (Test::new(), Server::start());
    test.app.open_server("bob@example.org:2222/srv");
    assert_eq!(test.title(), "SSH link");
    assert!(test.screen().contains("bob@example.org:2222/srv"));
    assert!(test.app.connections.is_empty() && test.app.waiting == 0);
    test.keys(&[KeyCode::Esc]);

    let profile = Profile { name: "Web server".into(), ..server.profile() };
    test.app.settings.save(None, profile.clone()).unwrap();
    for text in ["Web server".to_string(), profile.address()] {
        test.app.open_server(&text);
        test.settle();
        // The server is unknown, so Ferro asks first.
        assert!(test.screen().contains("Fingerprint"), "{text}: {}", test.screen());
        test.keys(&[KeyCode::Esc]);
    }
}

/// Scenario: Share every server
/// Scenario: Nothing to map
/// Scenario: No desktop
/// Scenario: Sharing is off
/// Scenario: Switch sharing off
#[test]
fn sharing() {
    let (mut test, server) = (Test::new(), Server::start());
    let (state, command) = (test.root.join("state"), |test: &mut Test, name| {
        test.app.run_command(name);
        test.settle();
    });
    let count = |state: &Path| fs::read_dir(state.join("bridge")).map_or(0, Iterator::count);
    test.app.share_through(Sharing::new(&state), false);
    command(&mut test, "map-drive");
    assert_eq!(test.app.note(), Some(ask::SHARING_IS_OFF));
    command(&mut test, "sharing");
    test.keys(&[KeyCode::Char(' '), KeyCode::Enter]);
    assert!(test.app.options.share_servers);
    test.app.share_through(Sharing::new(&state), true);
    command(&mut test, "map-drive");
    assert_eq!(test.app.note(), Some(ask::ONLY_ON_SERVER));
    command(&mut test, "unmap-drives");
    assert_eq!(test.app.note(), Some(ask::NO_DRIVES));
    assert_eq!(count(&state), 0);

    fs::write(server.path("home/film.mp4"), "film").unwrap();
    test.app.use_connection(server.open());
    test.settle();
    let note = fs::read_dir(state.join("bridge")).unwrap().next().unwrap().unwrap();
    assert!(fs::read_to_string(note.path()).unwrap().contains(&server.profile().address()));
    if !sys::has_desktop() {
        test.on("film.mp4");
        for key in [KeyCode::F(3), KeyCode::Enter] {
            test.app.show_note("");
            test.keys(&[key]);
            assert_eq!(test.app.note(), Some(ask::NEEDS_DESKTOP));
        }
    }
    let connection = Arc::clone(&test.app.connections[0]);
    test.app.close_connection(&connection);
    test.settle();
    let text = fs::read_to_string(note.path()).unwrap();
    assert!(!text.contains(&server.profile().address()));
    command(&mut test, "sharing");
    test.keys(&[KeyCode::Char(' '), KeyCode::Enter]);
    test.settle();
    assert!(!test.app.options.share_servers && !test.app.shares_servers);
    assert!(!note.path().exists());
}

/// Runs what the app gives to the terminal, as if a person had used the editor.
fn run_editor(test: &mut Test) {
    let Some(Outside::Run(line, folder)) = test.app.take_terminal_work() else {
        panic!("no editor: {} {:?}", test.title(), test.app.note())
    };
    let status = shell::build_command(&line, &folder).unwrap().status().unwrap();
    assert!(status.success(), "{line}: {status}");
    test.app.handle_command_end(None);
    test.settle();
}

/// An editor that replaces this text, or the whole file with a line on Windows.
fn replacing(old: &str, new: &str) -> String {
    match cfg!(windows) {
        true => format!("echo {new}>"),
        false => format!("sed -i s/{old}/{new}/"),
    }
}

/// Scenario: Rename on a server
/// Scenario: New folder on a server
/// Scenario: New name is in use on a server
#[test]
fn names_on_server() {
    let (mut test, server) = on_server();
    test.on("a.conf");
    test.keys(&[KeyCode::F(2)]);
    test.keys(&[KeyCode::Backspace; 6]);
    test.type_text("folder");
    test.keys(&[KeyCode::Enter]);
    assert_eq!(test.title(), "Rename a.conf");
    assert!(test.screen().contains("already in use"));
    test.keys(&[KeyCode::Backspace; 6]);
    test.type_text("b.conf");
    test.keys(&[KeyCode::Enter]);
    assert_eq!(test.app.note(), Some("Renamed a.conf to b.conf on Test."));
    assert_eq!(fs::read_to_string(server.path("home/b.conf")).unwrap(), "old");
    assert_eq!(test.app.active_panel().selected(), [server.there("home/b.conf")]);

    test.keys(&[KeyCode::F(7)]);
    test.type_text("My work");
    test.keys(&[KeyCode::Enter]);
    assert_eq!(test.app.note(), Some("Created the folder My work on Test."));
    assert!(server.path("home/My work").is_dir());
    assert_eq!(test.app.active_panel().selected(), [server.there("home/My work")]);
}

/// Scenario: Rename several items on a server
/// Scenario: Some names fail on a server
#[test]
fn rename_many_on_server() {
    let (mut test, server) = on_server();
    write_pattern(&mut test, "x #");
    assert!(test.screen().contains("On a server this cannot be undone."));
    test.keys(&[KeyCode::Enter]);
    assert_eq!(test.app.note(), Some("Renamed 2 items on Test."));
    assert!(server.path("home/x 1").is_dir());
    assert_eq!(fs::read_to_string(server.path("home/x 2.conf")).unwrap(), "old");
    let selected = [server.there("home/x 1"), server.there("home/x 2.conf")];
    assert_eq!(test.app.active_panel().selected(), selected);

    // Another program takes a name while the person looks at the list.
    write_pattern(&mut test, "y #");
    fs::write(server.path("home/y 2.conf"), "other").unwrap();
    test.keys(&[KeyCode::Enter]);
    let note =
        "Renamed 1 of 2 items on Test. x 2.conf: the name “y 2.conf” is already in use here.";
    assert_eq!(test.app.note(), Some(note));
    assert_eq!(fs::read_to_string(server.path("home/x 2.conf")).unwrap(), "old");
    assert_eq!(fs::read_to_string(server.path("home/y 2.conf")).unwrap(), "other");
    assert_eq!(test.app.active_panel().selected(), [server.there("home/y 1")]);
}

/// Scenario: View a file on a server
/// Scenario: Save an edited file
/// Scenario: File was changed on the server meanwhile
/// Scenario: The copy is cleaned up
#[test]
fn edit_on_server() {
    let (mut test, server) = on_server();
    let copies = |test: &Test| fs::read_dir(test.root.join("state/edit")).unwrap().count();
    let open = |test: &mut Test, program: &str| {
        test.on("a.conf");
        test.app.show_file(Some(program.into()), "");
        test.settle();
    };
    open(&mut test, if cfg!(windows) { "findstr old" } else { "grep -q old" });
    run_editor(&mut test);
    assert_eq!(copies(&test), 0);

    open(&mut test, &replacing("old", "new"));
    run_editor(&mut test);
    assert_eq!(test.app.note(), Some("Saved a.conf on Test."));
    assert_eq!(fs::read_to_string(server.path("home/a.conf")).unwrap().trim_end(), "new");
    assert_eq!(copies(&test), 0);

    open(&mut test, &replacing("new", "mine"));
    fs::write(server.path("home/a.conf"), "from somebody else").unwrap();
    run_editor(&mut test);
    assert_eq!(test.title(), "a.conf was changed on Test meanwhile");
    test.keys(&[KeyCode::Enter]);
    assert_eq!(test.app.note(), Some("Saved a (2).conf on Test."));
    assert_eq!(fs::read_to_string(server.path("home/a.conf")).unwrap(), "from somebody else");
    assert_eq!(fs::read_to_string(server.path("home/a (2).conf")).unwrap().trim_end(), "mine");

    open(&mut test, "echo more >>");
    fs::write(server.path("home/a.conf"), "again").unwrap();
    run_editor(&mut test);
    test.keys(&[KeyCode::Esc]);
    assert_eq!(fs::read_to_string(server.path("home/a.conf")).unwrap(), "again");
    assert_eq!(copies(&test), 1);

    test.on("folder");
    test.keys(&[KeyCode::F(4)]);
    assert!(test.screen().contains("is a folder"));
}

/// Scenario: Connection is lost while editing
#[test]
fn lost_while_editing() {
    let (mut test, server) = on_server();
    test.on("a.conf");
    test.app.show_file(Some(replacing("old", "mine")), "");
    test.settle();
    test.app.connections[0].close();
    run_editor(&mut test);
    assert_eq!(test.title(), "a.conf was not saved on Test");
    assert!(test.screen().contains("Connect again"));
    test.keys(&[KeyCode::Enter]);
    test.app.use_connection(server.open());
    test.settle();
    assert_eq!(test.app.note(), Some("Saved a.conf on Test."));
    assert_eq!(fs::read_to_string(server.path("home/a.conf")).unwrap().trim_end(), "mine");
}

/// Scenario: Move to a server and back
/// Scenario: Delete on a server
/// Scenario: No trash on a server
#[test]
fn move_and_delete_on_server() {
    let (mut test, server) = on_server();
    test.on("a.conf");
    test.keys(&[KeyCode::F(6)]);
    assert!(test.app.note().unwrap().starts_with("Moved a.conf to "), "{:?}", test.app.note());
    let moved = fs::read_to_string(test.app.panels[1].place.path.join("a.conf"));
    assert_eq!(moved.unwrap(), "old");
    assert!(!server.path("home/a.conf").exists());

    fs::write(server.path("home/folder/inside"), "x").unwrap();
    for key in [KeyCode::F(8), KeyCode::Delete] {
        test.on("folder");
        test.keys(&[key]);
        assert_eq!(test.title(), "Delete folder permanently from Test?");
        let screen = test.screen();
        assert!(screen.contains("A server has no trash.") && screen.contains("Delete 2 items"));
        // The first choice changes nothing.
        test.keys(&[KeyCode::Enter]);
        assert!(server.path("home/folder/inside").exists());
    }
    test.on("folder");
    test.keys(&[KeyCode::F(8), KeyCode::Tab, KeyCode::Enter]);
    assert!(!server.path("home/folder").exists());
    assert_eq!(test.app.note(), Some("Deleted folder permanently."));
}

/// Scenario: Take files out of an archive
#[cfg(unix)]
#[test]
fn archives() {
    let mut test = Test::new();
    let folder = test.root.join("from");
    fs::write(folder.join("photos/p.txt"), "p").unwrap();
    let tar = std::process::Command::new("tar")
        .current_dir(&folder)
        .args(["-cf", "x.tar", "photos", "b.txt"])
        .status();
    assert!(tar.unwrap().success());
    test.app.panels[0].refresh();
    test.settle();

    test.on("x.tar");
    test.keys(&[KeyCode::Enter]);
    let screen = test.screen();
    assert!(screen.contains("from/x.tar ") && !screen.contains("state"), "{screen}");
    test.on("photos");
    for key in [KeyCode::F(2), KeyCode::F(4), KeyCode::F(6), KeyCode::F(7), KeyCode::F(8)] {
        test.keys(&[key]);
        assert_eq!(test.app.note(), Some(archive::ONLY_READ), "{key}");
        assert!(test.app.dialogs.is_empty());
        test.app.note = None;
    }
    // The menus lead to the same place.
    test.keys(&[KeyCode::F(9)]);
    test.type_text("ad");
    assert_eq!(test.app.note(), Some(archive::ONLY_READ));
    test.keys(&[KeyCode::F(5)]);
    assert_eq!(test.read("to/photos/p.txt"), "p");

    // The archive in the other panel is no target.
    test.keys(&[KeyCode::Tab]);
    test.on("photos");
    for key in [KeyCode::F(5), KeyCode::F(6)] {
        test.app.note = None;
        test.keys(&[key]);
        assert_eq!(test.app.note(), Some(archive::ONLY_READ));
    }
    test.keys(&[KeyCode::Tab]);
    test.on("photos");
    test.keys(&[KeyCode::Enter, KeyCode::Backspace, KeyCode::Backspace]);
    let panel = test.app.active_panel();
    assert_eq!(panel.place.path, folder);
    assert_eq!(panel.entry(panel.cursor).unwrap().shown, "x.tar");
    test.keys(&[KeyCode::Enter]);
    test.type_text("cd pho");
    test.keys(&[KeyCode::Tab, KeyCode::Enter]);
    assert!(test.screen().contains("x.tar/photos"));
    test.app.run_command("favourites");
    test.keys(&[KeyCode::Enter]);
    assert!(test.screen().contains("A folder in an archive cannot be a favourite."));
    test.keys(&[KeyCode::Esc]);
    test.type_text("cd ../..");
    test.keys(&[KeyCode::Enter]);
    assert_eq!(test.app.active_panel().place.path, folder);
    archive::close(&test.root.join("state"));
}

/// Scenario: An archive on a server
#[test]
fn archive_on_server() {
    let (mut test, server) = on_server();
    fs::write(server.path("home/a.zip"), "").unwrap();
    test.app.active_panel().refresh();
    test.settle();
    test.on("a.zip");
    test.keys(&[KeyCode::Enter]);
    assert!(test.app.note().unwrap().starts_with("Copy the archive to this computer first"));
}

/// Waits for the work of a function, and its window.
fn wait_for_work(test: &mut Test) {
    while test.app.work.is_some() {
        test.app.update();
        std::thread::sleep(Duration::from_millis(2));
    }
    test.settle();
}

/// Presses Enter in the form for finding files.
fn find_files(test: &mut Test, name: &str, text: &str) {
    test.press(KeyCode::F(7), KeyModifiers::ALT);
    assert_eq!(test.title(), "Find files");
    test.type_text(name);
    test.keys(&[KeyCode::Tab]);
    test.type_text(text);
    test.app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    wait_for_work(test);
}

/// The name under the cursor of the active panel.
fn under_cursor(test: &mut Test) -> String {
    let panel = test.app.active_panel();
    panel.entry(panel.cursor).map_or("..".into(), |entry| entry.shown.clone())
}

/// Scenario: Go to a found item
/// Scenario: Go to a hidden item
/// Scenario: Search again
#[test]
fn find() {
    let mut test = Test::new();
    fs::write(test.root.join("from/photos/trip.txt"), "by train").unwrap();
    fs::write(test.root.join("from/photos/.trip.old"), "").unwrap();
    find_files(&mut test, "TRIP", "Train");
    let screen = test.screen();
    for text in ["1 item found. 2 folders searched.", "trip.txt", "8 B", "New search", "Go to"] {
        assert!(screen.contains(text), "{text}\n{screen}");
    }
    test.keys(&[KeyCode::Enter]);
    assert_eq!(test.app.panels[0].place.path, test.root.join("from/photos"));
    assert_eq!(under_cursor(&mut test), "trip.txt");

    test.keys(&[KeyCode::Backspace]);
    find_files(&mut test, "tripp", "");
    assert!(test.screen().contains("0 items found."));
    test.keys(&[KeyCode::Right, KeyCode::Enter]);
    assert_eq!(test.app.dialogs[0].value(0), "tripp");
    test.keys(&[KeyCode::Backspace, KeyCode::Tab, KeyCode::Tab, KeyCode::Char(' ')]);
    test.app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    wait_for_work(&mut test);
    assert!(test.screen().contains("2 items found."));
    test.keys(&[KeyCode::Home, KeyCode::Enter]);
    assert_eq!(test.title(), ".trip.old is hidden");
    test.keys(&[KeyCode::Enter]);
    assert_eq!(test.app.panels[0].place.path, test.root.join("from/photos"));
}

/// Scenario: Sizes after reading again
/// Scenario: Sort folders by size
#[test]
fn folder_sizes() {
    let mut test = Test::new();
    for (name, size) in [("photos/a", 3000), ("small/a", 5), ("tiny/a", 1)] {
        let path = test.root.join("from").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![0; size]).unwrap();
    }
    let count = |test: &mut Test| {
        test.app.run_command("folder-size");
        wait_for_work(test);
        test.app.note().unwrap().to_string()
    };
    test.app.active_panel().refresh();
    test.settle();
    // Windows lists the new time of a folder only after something has opened it.
    for _ in 0..2 {
        test.app.active_panel().cursor = 0;
        assert_eq!(count(&mut test), "3 folders hold 2.9 KB.");
        test.app.active_panel().refresh();
        test.settle();
    }
    fs::create_dir(test.root.join("from/new")).unwrap();
    test.app.active_panel().refresh();
    test.settle();
    test.app.active_panel().sort_by(Sort::Size, true);
    let panel = test.app.active_panel();
    let folders = panel.entries.iter().filter(|entry| entry.folder);
    let rows: Vec<_> = folders.map(|e| (e.shown.as_str(), e.size, e.counted)).collect();
    let sorted = [("photos", 3000, true), ("small", 5, true), ("tiny", 1, true), ("new", 0, false)];
    assert_eq!(rows, sorted);
    test.on("tiny");
    assert_eq!(count(&mut test), "tiny holds 1 B.");
    assert_eq!(under_cursor(&mut test), "tiny");
}

/// Scenario: Search on a server
/// Scenario: Connection is lost in a search
/// Scenario: Count folders on a server
#[test]
fn find_on_server() {
    let (mut test, server) = on_server();
    fs::create_dir(server.path("home/folder/deep")).unwrap();
    fs::write(server.path("home/folder/deep/b.conf"), "x".repeat(100_000) + "Port 22").unwrap();
    fs::write(server.path("home/folder/c.conf"), "\0port 22").unwrap();
    test.on("folder");
    test.app.run_command("folder-size");
    wait_for_work(&mut test);
    assert_eq!(test.app.note(), Some("folder holds 98 KB."));
    assert!(test.screen().contains("98 KB"));

    find_files(&mut test, "*.conf", "");
    assert!(test.screen().contains("3 items found. 3 folders searched."));
    test.keys(&[KeyCode::Esc]);
    find_files(&mut test, "", "port 22");
    let screen = test.screen();
    assert!(screen.contains("1 item found.") && screen.contains("folder/deep/b.conf"), "{screen}");
    test.keys(&[KeyCode::Enter]);
    assert_eq!(test.app.active_panel().selected(), [server.there("home/folder/deep/b.conf")]);

    test.app.connections[0].close();
    find_files(&mut test, "", "");
    assert!(test.screen().contains("The connection was lost."), "{}", test.screen());
}

/// Scenario: Tab with and without text
#[test]
fn tab() {
    let mut test = Test::new();
    test.keys(&[KeyCode::Tab]);
    assert_eq!(test.app.active, 1);
    test.press(KeyCode::BackTab, KeyModifiers::SHIFT);
    test.type_text("cd ph");
    test.keys(&[KeyCode::Tab]);
    assert_eq!(
        (test.app.active, test.app.line.text()),
        (0, &*format!("cd photos{MAIN_SEPARATOR}"))
    );
    test.press(KeyCode::BackTab, KeyModifiers::SHIFT);
    assert_eq!(test.app.active, 1);
    test.press(KeyCode::BackTab, KeyModifiers::SHIFT);
    test.keys(&[KeyCode::Enter]);
    assert_eq!(test.app.panels[0].place.path, test.root.join("from/photos"));
    test.keys(&[KeyCode::Backspace]);
    test.screen();
    test.type_text("cat ");
    test.keys(&[KeyCode::Tab]);
    assert!(test.app.note().unwrap().starts_with("4 names fit: a.txt, b.txt, c.txt, photos"));
}

/// Scenario: Complete on a server
#[test]
fn tab_on_server() {
    let (mut test, _server) = on_server();
    for (line, expected) in [("c", "cd "), ("cd fo", "cd folder/"), ("cd a", "cd a")] {
        test.app.line.set(line);
        test.keys(&[KeyCode::Tab]);
        assert_eq!(test.app.line.text(), expected);
    }
    for (line, note) in [("cat a", ask::ONLY_CD_ON_SERVER), ("cd /x/y", "On a server Tab knows")] {
        test.app.line.set(line);
        test.keys(&[KeyCode::Tab]);
        assert_eq!(test.app.line.text(), line);
        assert!(test.app.note().unwrap().starts_with(note));
    }
}

/// Scenario: Add a favourite
/// Scenario: Remove a favourite
/// Scenario: Favourites in the list of places
/// Scenario: The folder is gone
#[test]
fn favourites() {
    let mut test = Test::new();
    let (photos, file) = (test.root.join("from/photos"), test.root.join("config/settings.toml"));
    test.app.active_panel().open_path(photos.clone());
    test.settle();
    test.press(KeyCode::Char('b'), KeyModifiers::CONTROL);
    test.keys(&[KeyCode::Enter]);
    assert_eq!(test.app.dialogs[0].value(0), "photos");
    test.keys(&[KeyCode::Enter]);
    assert_eq!(test.app.note(), Some("photos is a favourite now."));
    assert_eq!(Options::load(&file).unwrap().favourites["photos"], [photos.to_str().unwrap()]);

    test.app.active_panel().go_up();
    test.press(KeyCode::Char('b'), KeyModifiers::CONTROL);
    test.keys(&[KeyCode::Enter]);
    assert_eq!(test.app.panels[0].place.path, photos);

    // The last place is the favourite. Its folder is gone in the second turn.
    for is_there in [true, false] {
        test.app.active_panel().go_up();
        test.app.show_places(0);
        assert!(test.screen().contains("photos"));
        test.keys(&[KeyCode::End, KeyCode::Enter]);
        assert_eq!(test.app.panels[0].place.path == photos, is_there);
        if is_there {
            test.app.active_panel().go_up();
            test.settle();
            fs::remove_dir(&photos).unwrap();
        }
    }
    assert!(test.app.dialogs[0].error.starts_with("There is no folder"));
    test.keys(&[KeyCode::Esc]);
    test.press(KeyCode::Char('b'), KeyModifiers::CONTROL);
    test.keys(&[KeyCode::Enter]);
    assert!(test.app.dialogs[0].error.starts_with("There is no folder"));
    let remove = test.app.dialogs[0].buttons.iter().position(|one| one.name == "Remove");
    test.app.press_button(remove.unwrap());
    assert!(Options::load(&file).unwrap().favourites.is_empty());
}

/// Scenario: The connection is not saved
/// Scenario: A favourite on an open server
/// Scenario: A favourite on a closed server
/// Scenario: Connecting to a favourite is cancelled
#[test]
fn favourites_on_server() {
    let (mut test, server) = on_server();
    let folder = server.there("home/folder");
    let open = |test: &mut Test, server: &str| {
        let (server, path) = (server.to_string(), folder.clone());
        test.app.follow(Next::OpenSaved { server, path });
    };
    let at = |test: &Test| test.app.panels[0].place.path.clone();
    let first = at(&test);
    open(&mut test, "Other");
    assert!(test.app.note().unwrap().starts_with("There is no saved connection Other."));
    assert_eq!(at(&test), first);
    open(&mut test, "Test");
    test.settle();
    assert_eq!((at(&test), test.app.connections.len()), (folder.clone(), 1));

    // Not connected any more, but saved.
    test.app.settings.save(None, server.profile()).unwrap();
    let connection = Arc::clone(&test.app.connections[0]);
    test.app.close_connection(&connection);
    test.settle();
    open(&mut test, "Test");
    test.settle();
    assert!(test.screen().contains("Fingerprint"));
    test.app.dialogs.clear();
    test.app.use_connection(server.open());
    test.settle();
    assert_eq!(at(&test), folder);

    // After a cancel the server opens as usual.
    test.app.close_connection(&Arc::clone(&test.app.connections[0]));
    test.settle();
    open(&mut test, "Test");
    test.settle();
    test.keys(&[KeyCode::Esc]);
    test.app.open_server("Test");
    test.settle();
    test.app.dialogs.clear();
    test.app.use_connection(server.open());
    test.settle();
    assert_eq!(at(&test), first);
}

/// Above `C:\` there are the other disks.
#[cfg(windows)]
#[test]
fn disks_above() {
    let mut test = Test::new();
    test.app.active_panel().open_path("C:\\".into());
    test.settle();
    let panel = test.app.active_panel();
    assert!(panel.has_up() && panel.entry(0).is_none());
    assert!(test.screen().contains("Other disks"));
    for key in [KeyCode::Enter, KeyCode::Backspace] {
        test.keys(&[key]);
        assert_eq!(test.title(), "Places");
        assert!(test.screen().contains("C:"));
        test.keys(&[KeyCode::Esc]);
    }
    test.type_text("c:");
    test.keys(&[KeyCode::Enter]);
    assert_eq!(test.app.panels[0].place.path.as_os_str(), "C:\\");
}

impl Test {
    fn cursor(&self) -> &str {
        let panel = &self.app.panels[self.app.active];
        panel.entry(panel.cursor).map_or("..", |entry| &entry.shown)
    }

    fn marks(&self, panel: usize) -> Vec<&str> {
        let panel = &self.app.panels[panel];
        let marked = panel.entries.iter().filter(|entry| panel.is_picked(entry));
        marked.map(|entry| entry.shown.as_str()).collect()
    }

    /// Writes a pattern into the open form.
    fn enter_pattern(&mut self, pattern: &str) {
        self.press(KeyCode::Char('w'), KeyModifiers::CONTROL);
        self.type_text(pattern);
        self.keys(&[KeyCode::Enter]);
    }
}

/// Scenario: Select by a pattern
/// Scenario: Only the cursor is on an item
#[test]
fn select_by_pattern() {
    let mut test = Test::new();
    test.on("c.txt");
    test.type_text("+");
    assert_eq!(test.title(), "Select by a pattern");
    test.enter_pattern("a* b*");
    assert_eq!(test.marks(0), ["a.txt", "b.txt"]);
    assert_eq!(test.app.note(), Some("2 items selected."));
    test.type_text("-");
    test.enter_pattern("a*");
    assert_eq!(test.marks(0), ["b.txt"]);
    test.type_text("*");
    assert_eq!(test.marks(0), ["a.txt", "c.txt"]);
    // In a command they are letters.
    test.type_text("ls *-+");
    assert_eq!((test.app.line.text(), test.title()), ("ls *-+", ""));
}

/// Scenario: Filter the files
/// Scenario: Hidden files stay out of jobs
/// Scenario: The filter ends
#[test]
fn filter() {
    let mut test = Test::new();
    test.on("b.txt");
    test.type_text("  ");
    test.keys(&[KeyCode::F(9)]);
    test.type_text("ll");
    test.enter_pattern("a* c*");
    let shown = |test: &Test| test.app.panels[0].entries.len();
    assert_eq!((shown(&test), test.marks(0)), (3, vec!["c.txt"]));
    assert!(test.screen().contains("only a* c*"));
    test.keys(&[KeyCode::F(5)]);
    assert!(test.root.join("to/c.txt").exists() && !test.root.join("to/b.txt").exists());
    // Not even while the folder is still being read.
    test.app.panels[0].pick_all();
    test.app.panels[0].use_filter("a*".into());
    assert_eq!(test.app.panels[0].selected().len(), 2);
    test.settle();

    test.app.run_command("filter");
    assert_eq!(test.app.dialogs[0].value(0), "a*");
    test.enter_pattern("");
    assert_eq!(shown(&test), 4);
    test.app.run_command("filter");
    test.enter_pattern("z");
    assert_eq!(shown(&test), 1);
    test.on("photos");
    test.keys(&[KeyCode::Enter, KeyCode::Backspace]);
    assert_eq!(shown(&test), 4);
}

/// Scenario: Compare with a server
#[test]
fn compare_with_server() {
    let (mut test, server) = on_server();
    for (name, text) in [("same", "1"), ("other", "1"), ("new", "1")] {
        fs::write(server.path("home").join(name), text).unwrap();
    }
    for (name, text) in [("same", "1"), ("other", "2"), ("a.conf", "old")] {
        fs::write(test.root.join("to").join(name), text).unwrap();
    }
    test.app.run_command("refresh-both");
    test.settle();
    test.app.run_command("compare");
    test.keys(&[KeyCode::Right, KeyCode::Enter]);
    let start = Instant::now();
    while test.app.work.is_some() {
        assert!(start.elapsed() < Duration::from_secs(10), "still busy");
        test.app.update();
    }
    assert!(test.app.dialogs.is_empty());
    assert_eq!((test.marks(0), test.marks(1)), (vec!["folder", "new", "other"], vec!["other"]));
    assert_eq!(test.app.note(), Some("3 items selected here, 1 in the other panel."));
}

/// Scenario: A server folder that changed
#[test]
fn compare_reads_again() {
    let (mut test, server) = on_server();
    fs::write(server.path("home/late"), "1").unwrap();
    test.app.run_command("compare");
    test.keys(&[KeyCode::Right, KeyCode::Enter]);
    wait_for_work(&mut test);
    assert!(test.marks(0).contains(&"late"), "{:?}", test.marks(0));
}

/// Scenario: Work that does not stop
#[test]
fn work_that_hangs() {
    let mut test = Test::new();
    let (end, wait) = std::sync::mpsc::channel::<()>();
    let work = Work::new("Slow", move |_| {
        let _ = wait.recv();
        Next::Note("Late".into())
    });
    test.app.follow(Next::Work(work.until_stopped()));
    for _ in 0..2 {
        assert_eq!(test.title(), "Slow");
        test.app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    }
    assert!(test.app.dialogs.is_empty());
    test.app.close();
    assert!(!test.app.is_done());
    test.app.work_limit = Instant::now();
    assert!(test.app.is_done());
    drop(end);
    wait_for_work(&mut test);
    assert_eq!(test.app.note(), Some("Late"));
}

/// Scenario: Jump while typing
/// Scenario: No name fits
/// Scenario: Other hits
/// Scenario: Shorten the text
#[test]
fn jump() {
    let mut test = Test::new();
    test.press(KeyCode::Char('s'), KeyModifiers::CONTROL);
    test.type_text("B");
    assert_eq!(test.cursor(), "b.txt");
    test.type_text("x");
    assert!(test.app.line.is_empty() && test.screen().contains(" Jump to: B "));
    test.keys(&[KeyCode::Backspace]);
    test.type_text("txt");
    assert_eq!(test.cursor(), "a.txt");
    test.press(KeyCode::Char('s'), KeyModifiers::CONTROL);
    assert_eq!(test.cursor(), "b.txt");
    test.keys(&[KeyCode::Down, KeyCode::Down]);
    assert_eq!(test.cursor(), "a.txt");
    test.keys(&[KeyCode::Up]);
    assert_eq!(test.cursor(), "c.txt");
    test.keys(&[KeyCode::Esc, KeyCode::Up]);
    assert_eq!(test.cursor(), "b.txt");
    assert!(!test.screen().contains("Jump to"));
    for (width, height) in [(1, 1), (7, 3), (20, 8)] {
        test.app.start_jump();
        test.screen_of(width, height);
    }
}

/// Scenario: Open the found item
/// Scenario: Another key ends the jump
#[test]
fn end_of_jump() {
    let mut test = Test::new();
    test.press(KeyCode::Char('s'), KeyModifiers::CONTROL);
    test.type_text("b");
    test.keys(&[KeyCode::F(5)]);
    assert_eq!(test.read("to/b.txt"), "b");
    test.type_text("ls");
    assert_eq!(test.app.line.text(), "ls");

    // The found folder opens, and the line stays for later.
    test.press(KeyCode::Char('s'), KeyModifiers::CONTROL);
    test.type_text("ph");
    test.keys(&[KeyCode::Enter]);
    assert_eq!(test.app.panels[0].place.path, test.root.join("from/photos"));
    test.type_text(" a");
    assert_eq!(test.app.line.text(), "ls a");

    // With an empty line Tab switches the panel.
    test.keys(&[KeyCode::Esc]);
    test.press(KeyCode::Char('s'), KeyModifiers::CONTROL);
    test.keys(&[KeyCode::Tab]);
    assert!(test.app.active == 1 && test.app.panels.iter().all(|panel| panel.jump.is_none()));
}
