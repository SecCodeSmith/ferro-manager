//! The row of menus at the top. Both apps have the same names and letters.

/// The name of an entry with its letter, its action and the key that does the same.
pub type Entry = (&'static str, &'static str, &'static str);

/// The entries for one panel. Its number follows the name of the action. The first section also
/// gets the saved connections.
const PANEL: &[&[Entry]] = &[
    &[("SS_H link…", "link", "")],
    &[("_Disconnect", "disconnect", "")],
    &[
        ("Sort by _name", "sort::Name", ""),
        ("Sort by _size", "sort::Size", ""),
        ("Sort by _time", "sort::Modified", ""),
        ("Re_verse order", "reverse", ""),
    ],
    &[("_Places…", "places", ""), ("_Go to folder", "go-to", ""), ("_Read again", "refresh", "")],
];
const ACTIONS: &[&[Entry]] = &[
    &[("_Copy to other panel", "copy", "F5"), ("_Move to other panel", "move", "F6")],
    &[("Move to _trash", "trash", "F8"), ("_Delete permanently…", "delete", "<Shift>Delete")],
    &[
        ("_Undo", "undo", "<Control>z"),
        ("_History…", "history", "<Control>j"),
        ("_Pause or cancel…", "jobs", "<Control>p"),
    ],
    &[("E_xit", "exit", "<Control>q")],
];
const PANELS: &[&[Entry]] = &[
    &[("Show _hidden files", "hidden", "<Control>h")],
    &[
        ("S_wap panels", "swap", "<Control>u"),
        ("Same folder in _other panel", "same-folder", "<Alt>i"),
    ],
    &[
        ("First panel _larger", "larger", "<Alt><Shift>Right"),
        ("First panel _smaller", "smaller", "<Alt><Shift>Left"),
    ],
    &[
        ("_Command line", "command-line", ""),
        ("Command o_utput", "output", "<Control>o"),
        ("Stop co_mmand", "stop", "<Control>c"),
    ],
];
const CONNECTIONS: &[&[Entry]] = &[
    &[("_Open connection…", "open-connection", ""), ("_New connection…", "new-connection", "")],
    &[("Connection _settings…", "connection-settings", ""), ("SSH _keys…", "ssh-keys", "")],
];
const SETTINGS: &[&[Entry]] = &[
    &[
        ("_Copying and start…", "copying", ""),
        ("_Layout…", "layout", ""),
        ("_File list…", "file-list", ""),
        ("Co_nfirmation…", "confirmation", ""),
        ("Colou_rs…", "colours", ""),
    ],
    &[("All _keys…", "keys", "F1"), ("_About Ferro…", "about", "")],
];

/// The menus from left to right: letter, rest of the name, entries, and the panel it belongs to.
pub type Menu = (&'static str, &'static str, &'static [&'static [Entry]], Option<usize>);
pub const MENUS: [Menu; 6] = [
    ("L", "eft", PANEL, Some(0)),
    ("A", "ctions", ACTIONS, None),
    ("P", "anels", PANELS, None),
    ("C", "onnections", CONNECTIONS, None),
    ("S", "ettings", SETTINGS, None),
    ("R", "ight", PANEL, Some(1)),
];

/// Keys that no menu shows.
pub const OTHER_KEYS: &[(&str, &str)] = &[
    ("F9", "Menus, then a letter for each step"),
    ("Any letter", "Write a command, for example cd"),
    ("Ctrl+Enter", "Selected names into the command"),
    ("Up, Down", "Earlier commands, in the command line"),
    ("Tab", "Other panel"),
    ("Enter", "Open"),
    ("Backspace, Alt+Up", "Folder above"),
    ("Alt+Left, Alt+Right", "Back, forward"),
    ("Insert", "Select or not, and go on"),
    ("Shift+Up, Shift+Down", "Select several"),
    ("Ctrl+A", "Select all"),
    ("Ctrl+L", "Go to a folder"),
    ("Ctrl+R", "Read both folders again"),
    ("Alt+F1, Alt+F2", "Places for the left or right panel"),
    ("Escape", "Close a menu or a window"),
];

/// The letter that chooses an entry.
pub fn letter(name: &str) -> Option<char> {
    let (_, rest) = name.split_once('_')?;
    rest.chars().next().map(|c| c.to_ascii_lowercase())
}

/// `<Control>z` becomes `Ctrl+Z`.
pub fn key_name(key: &str) -> String {
    let (mut text, mut rest) = (String::new(), key);
    while let Some((modifier, more)) = rest.strip_prefix('<').and_then(|r| r.split_once('>')) {
        text.push_str(if modifier == "Control" { "Ctrl" } else { modifier });
        text.push('+');
        rest = more;
    }
    text.push_str(&if rest.len() == 1 { rest.to_uppercase() } else { rest.to_string() });
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Scenario: Every letter is clear
    #[test]
    fn letters() {
        let mut names: Vec<&str> = MENUS.iter().map(|menu| menu.0).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), MENUS.len());
        for (menu, _, sections, _) in MENUS {
            let mut letters = Vec::new();
            for (name, _, _) in sections.iter().copied().flatten() {
                let letter = letter(name);
                assert!(letter.is_some() && !letters.contains(&letter), "{menu}: {name}");
                letters.push(letter);
            }
        }
    }

    #[test]
    fn key_names() {
        assert_eq!(key_name("<Control>z"), "Ctrl+Z");
        assert_eq!(key_name("<Alt><Shift>Right"), "Alt+Shift+Right");
        assert_eq!(key_name("F5"), "F5");
    }
}
