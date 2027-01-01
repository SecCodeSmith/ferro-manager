//! The row of menus at the top. Both apps have the same names and letters.

/// The name of an entry with its letter, and its command.
pub type Entry = (&'static str, &'static str);

/// The entries for one panel. Its number follows the name of the command. The first section also
/// gets the saved connections.
const PANEL: &[&[Entry]] = &[
    &[("SS_H link…", "link")],
    &[("_Disconnect", "disconnect")],
    &[
        ("Sort by _name", "sort::Name"),
        ("Sort by _size", "sort::Size"),
        ("Sort by _time", "sort::Modified"),
        ("Re_verse order", "reverse"),
        ("Fi_lter…", "filter"),
    ],
    &[
        ("_Places…", "places"),
        ("_Favourites…", "favourites"),
        ("_Go to folder", "go-to"),
        ("_Read again", "refresh"),
    ],
];
const TO_TRASH: &str = if cfg!(windows) { "Move _to the Recycle Bin" } else { "Move to _trash" };
const ACTIONS: &[&[Entry]] = &[
    &[
        ("_Copy to other panel", "copy"),
        ("_Move to other panel", "move"),
        ("_Rename…", "rename"),
        ("_New folder…", "new-folder"),
    ],
    &[("_View", "view"), ("_Edit", "edit"), ("Find _files…", "find")],
    &[
        ("Permi_ssions…", "permissions"),
        ("Create _link…", "new-link"),
        ("Folder si_ze", "folder-size"),
    ],
    &[(TO_TRASH, "trash"), ("_Delete permanently…", "delete")],
    &[("_Undo", "undo"), ("_History…", "history"), ("_Pause or cancel…", "jobs")],
    &[("E_xit", "exit")],
];
const PANELS: &[&[Entry]] = &[
    &[("Show _hidden files", "hidden"), ("_Jump to a name", "jump")],
    &[
        ("Select by _pattern…", "mark-pattern"),
        ("U_nselect by pattern…", "unmark-pattern"),
        ("_Invert the selection", "invert"),
        ("Compa_re folders…", "compare"),
    ],
    &[("S_wap panels", "swap"), ("Same folder in _other panel", "same-folder")],
    &[("First panel _larger", "larger"), ("First panel _smaller", "smaller")],
    &[("_Command line", "command-line"), ("Command o_utput", "output"), ("Stop co_mmand", "stop")],
];
const CONNECTIONS: &[&[Entry]] = &[
    &[("_Open connection…", "open-connection"), ("_New connection…", "new-connection")],
    &[("Connection _settings…", "connection-settings"), ("SSH _keys…", "ssh-keys")],
    &[
        ("Open folder in _VS Code", "open-vscode"),
        ("_Map folder as drive", "map-drive"),
        ("_Unmap drives", "unmap-drives"),
    ],
];
const SETTINGS: &[&[Entry]] = &[
    &[
        ("_Copying and start…", "copying"),
        ("_Layout…", "layout"),
        ("_File list…", "file-list"),
        ("Co_nfirmation…", "confirmation"),
        ("_Sharing…", "sharing"),
        ("Colou_rs…", "colours"),
    ],
    &[("All _keys…", "keys"), ("Change ke_ys…", "change-keys"), ("_About Ferro…", "about")],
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

/// Keys that are always the same.
pub const OTHER_KEYS: &[(&str, &str)] = &[
    ("F9", "Menus, then a letter for each step"),
    ("Any letter", "Write a command, for example cd"),
    ("Ctrl+Enter", "Selected names into the command"),
    ("Up, Down", "Earlier commands, in the command line"),
    ("Tab", "Other panel, or complete a name in a command"),
    ("Shift+Tab", "Other panel, also while writing"),
    ("Enter", "Open"),
    ("Backspace", "Folder above"),
    ("Space or Insert", "Select or not, and go on"),
    ("Shift+Up, Shift+Down", "Select several"),
    ("+, -, *", "Select or unselect by a pattern, invert"),
    ("Ctrl+A", "Select all"),
    ("Escape", "Close a menu or a window"),
];

/// The letter that chooses an entry.
pub fn letter(name: &str) -> Option<char> {
    let (_, rest) = name.split_once('_')?;
    rest.chars().next().map(|c| c.to_ascii_lowercase())
}

/// The name of an entry without the mark of its letter.
pub fn plain_name(name: &str) -> String {
    name.replace(['_', '…'], "")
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
            for (name, _) in sections.iter().copied().flatten() {
                let letter = letter(name);
                assert!(letter.is_some() && !letters.contains(&letter), "{menu}: {name}");
                letters.push(letter);
            }
        }
    }
}
