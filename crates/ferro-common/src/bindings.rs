//! Which key does what. Every command of the menus can get another key.

use std::collections::BTreeMap;
use std::fmt;

use crate::menu::{MENUS, plain_name};

/// The keys as the settings file has them: only the commands that were changed.
pub type ChangedKeys = BTreeMap<String, Vec<String>>;

/// The keys that Ferro has without any settings.
const DEFAULT_KEYS: &[(&str, &[&str])] = &[
    ("copy", &["F5"]),
    ("move", &["F6"]),
    ("rename", &["F2", "Shift+F6"]),
    ("view", &["F3"]),
    ("edit", &["F4"]),
    ("new-folder", &["F7"]),
    ("trash", &["F8", "Delete"]),
    ("delete", &["Shift+Delete", "Shift+F8"]),
    ("undo", &["Ctrl+Z"]),
    ("history", &["Ctrl+J"]),
    ("jobs", &["Ctrl+P"]),
    ("exit", &["F10", "Ctrl+Q"]),
    ("hidden", &["Ctrl+H"]),
    ("swap", &["Ctrl+U"]),
    ("same-folder", &["Alt+I"]),
    ("larger", &["Alt+Shift+Right"]),
    ("smaller", &["Alt+Shift+Left"]),
    ("output", &["Ctrl+O"]),
    (STOP, &["Ctrl+C"]),
    ("keys", &["F1"]),
    ("go-to", &["Ctrl+L"]),
    ("up", &["Alt+Up"]),
    ("back", &["Alt+Left"]),
    ("forward", &["Alt+Right"]),
    ("refresh-both", &["Ctrl+R"]),
    ("find", &["Alt+F7", "Ctrl+F"]),
    ("jump", &["Ctrl+S"]),
    ("favourites", &["Ctrl+B"]),
    ("places-left", &["Alt+F1"]),
    ("places-right", &["Alt+F2"]),
];

/// Commands that no menu shows.
const OTHER_COMMANDS: &[(&str, &str)] = &[
    ("up", "Folder above"),
    ("back", "Back"),
    ("forward", "Forward"),
    ("refresh-both", "Read both folders again"),
    ("places-left", "Places for the left panel"),
    ("places-right", "Places for the right panel"),
];

/// Names that fit on a button.
const SHORT_NAMES: &[(&str, &str)] = &[
    ("keys", "Help"),
    ("copy", "Copy"),
    ("move", "Move"),
    ("rename", "Rename"),
    ("new-folder", "Folder"),
    ("trash", "Trash"),
    ("delete", "Delete"),
    ("undo", "Undo"),
    ("exit", "Exit"),
];

/// Ctrl+C has this meaning in every terminal, so it cannot be changed.
const STOP: &str = "stop";

/// Keys that the apps, a command line or a terminal need. Terminals send Enter for Ctrl+M and Tab
/// for Ctrl+I.
const FIXED_KEYS: &[&str] = &[
    "Ctrl+A",
    "Ctrl+C",
    "Ctrl+V",
    "Ctrl+X",
    "Ctrl+W",
    "Ctrl+M",
    "Ctrl+I",
    "Ctrl+Enter",
    "Alt+Enter",
    "Alt+P",
    "Alt+N",
];

const NAMED_KEYS: &[&str] = &[
    "Delete",
    "Insert",
    "Left",
    "Right",
    "Up",
    "Down",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Enter",
    "Space",
    "Tab",
    "Backspace",
    "Escape",
];

/// A key together with Ctrl, Alt and Shift.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chord {
    control: bool,
    alt: bool,
    shift: bool,
    /// One small letter or sign, a name from the list above, or F1 to F12.
    key: String,
}

impl Chord {
    /// Nothing for a key that Ferro does not know, such as Shift alone.
    pub fn new(key: &str, control: bool, alt: bool, mut shift: bool) -> Option<Self> {
        let mut letters = key.chars();
        let key = match (letters.next()?, letters.next()) {
            (' ', None) => "Space".to_string(),
            (c, None) if c.is_control() => return None,
            (c, None) => {
                // Shift is already part of a sign like `?`, and keyboards differ there.
                shift = c.is_alphabetic() && (shift || c.is_uppercase());
                c.to_lowercase().collect()
            }
            _ => match read_function_key(key) {
                // Many terminals send F13 to F24 for Shift with F1 to F12.
                Some(number @ 13..=24) => {
                    shift = true;
                    format!("F{}", number - 12)
                }
                Some(number) => format!("F{number}"),
                None => NAMED_KEYS.iter().find(|name| name.eq_ignore_ascii_case(key))?.to_string(),
            },
        };
        Some(Self { control, alt, shift, key })
    }

    /// Reads a text like `Ctrl+Shift+F5`.
    pub fn parse(text: &str) -> Option<Self> {
        let (mut rest, mut modifiers) = (text.trim(), [false; 3]);
        'modifiers: loop {
            for (name, is_held) in ["Ctrl+", "Alt+", "Shift+"].iter().zip(&mut modifiers) {
                let start = rest.get(..name.len());
                if start.is_some_and(|start| start.eq_ignore_ascii_case(name)) {
                    *is_held = true;
                    rest = &rest[name.len()..];
                    continue 'modifiers;
                }
            }
            let [control, alt, shift] = modifiers;
            // A text has the large letter of the keyboard, without Shift.
            let is_letter = rest.chars().count() == 1;
            let key = if is_letter { rest.to_lowercase() } else { rest.to_string() };
            return Self::new(&key, control, alt, shift);
        }
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn has_control(&self) -> bool {
        self.control
    }

    pub fn has_alt(&self) -> bool {
        self.alt
    }

    pub fn has_shift(&self) -> bool {
        self.shift
    }

    pub fn is_function_key(&self) -> bool {
        read_function_key(&self.key).is_some()
    }

    /// Whether a text field needs this key.
    pub fn edits_text(&self) -> bool {
        !self.control && !self.alt && !self.is_function_key()
    }

    /// Whether this key moves in a window or closes it, so that it is never a new key.
    pub fn moves_in_window(&self) -> bool {
        self.edits_text() && self.key.chars().count() > 1 && self.key != "Delete"
    }

    /// Why no command can have this key.
    fn find_reason_against(&self) -> Option<String> {
        if self.to_string() == "F9" {
            return Some("F9 always opens the menus.".into());
        }
        if self.edits_text() && self.key != "Delete" {
            return Some(format!(
                "{self} is needed for writing and moving. Use a function key, or Ctrl or Alt with \
                 another key."
            ));
        }
        let is_fixed = FIXED_KEYS.contains(&self.to_string().as_str()) || self.key == "Escape";
        is_fixed.then(|| format!("{self} has a fixed meaning. Use another key."))
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let held = [(self.control, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")];
        for (_, name) in held.iter().filter(|(is_held, _)| *is_held) {
            f.write_str(name)?;
        }
        match self.key.chars().count() {
            1 => f.write_str(&self.key.to_uppercase()),
            _ => f.write_str(&self.key),
        }
    }
}

fn read_function_key(key: &str) -> Option<u8> {
    let number = key.strip_prefix(['F', 'f'])?.parse().ok()?;
    (1..=24).contains(&number).then_some(number)
}

fn default_keys(command: &str) -> Vec<Chord> {
    let keys = DEFAULT_KEYS.iter().find(|(name, _)| *name == command).map_or(&[][..], |k| k.1);
    keys.iter().filter_map(|key| Chord::parse(key)).collect()
}

/// Every command with its name, the common ones first. The left and the right menu have the same
/// ones for a panel.
fn list_commands() -> impl Iterator<Item = (&'static str, String)> {
    let common = MENUS.iter().filter(|menu| menu.3.is_none());
    let menus = common.chain(MENUS.iter().filter(|menu| menu.3 == Some(0)));
    let entries = menus.flat_map(|menu| menu.2.iter().copied().flatten());
    let entries = entries.map(|(name, command)| (*command, plain_name(name)));
    entries.chain(OTHER_COMMANDS.iter().map(|(command, name)| (*command, name.to_string())))
}

/// A command with its keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub command: &'static str,
    pub name: String,
    pub keys: Vec<Chord>,
}

impl Binding {
    pub fn can_change(&self) -> bool {
        self.command != STOP
    }

    /// All keys in one text. It is empty without a key.
    pub fn describe_keys(&self) -> String {
        self.keys.iter().map(Chord::to_string).collect::<Vec<_>>().join(", ")
    }
}

/// What to do with the keys of a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyChange {
    Use(Chord),
    Remove,
    Reset,
}

/// The keys of all commands. No key belongs to two of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bindings(Vec<Binding>);

impl Bindings {
    /// Changed keys go before the default ones. What cannot be used is left out and reported.
    pub fn new(changed: &ChangedKeys) -> (Self, Vec<String>) {
        let all = list_commands().map(|(command, name)| Binding { command, name, keys: vec![] });
        let mut bindings = Self(all.collect());
        let mut problems = Vec::new();
        for (command, keys) in changed {
            let known = bindings.0.iter().position(|b| b.command == command && b.can_change());
            let Some(index) = known else {
                problems.push(format!("There is no command “{command}”."));
                continue;
            };
            for text in keys {
                let key = Chord::parse(text).ok_or_else(|| format!("There is no key “{text}”."));
                match key.and_then(|key| bindings.check(command, &key).map(|()| key)) {
                    Ok(key) => bindings.0[index].keys.push(key),
                    Err(reason) => problems.push(reason),
                }
            }
        }
        for index in 0..bindings.0.len() {
            let command = bindings.0[index].command;
            if !changed.contains_key(command) || command == STOP {
                let mut keys = default_keys(command);
                keys.retain(|key| bindings.find_command(key).is_none());
                bindings.0[index].keys = keys;
            }
        }
        (bindings, problems)
    }

    /// Every command, the common ones first.
    pub fn all(&self) -> &[Binding] {
        &self.0
    }

    fn find(&self, key: &Chord) -> Option<&Binding> {
        self.0.iter().find(|binding| binding.keys.contains(key))
    }

    pub fn find_command(&self, key: &Chord) -> Option<&'static str> {
        self.find(key).map(|binding| binding.command)
    }

    /// The key that menus and buttons show.
    pub fn first_key(&self, command: &str) -> Option<&Chord> {
        self.0.iter().find(|binding| binding.command == command)?.keys.first()
    }

    /// A name for the button of this key.
    pub fn short_name(&self, key: &Chord) -> Option<&str> {
        let binding = self.find(key)?;
        let short = SHORT_NAMES.iter().find(|(command, _)| *command == binding.command);
        Some(short.map_or(&binding.name, |(_, name)| name))
    }

    /// Whether the command can have this key, or why not.
    fn check(&self, command: &str, key: &Chord) -> Result<(), String> {
        if let Some(reason) = key.find_reason_against() {
            return Err(reason);
        }
        match self.find(key) {
            Some(other) if other.command != command => {
                Err(format!("{key} is used by “{}”. Change it there first.", other.name))
            }
            _ => Ok(()),
        }
    }

    /// Writes a change into the settings, or says why it is not possible.
    pub fn change(
        &self,
        changed: &mut ChangedKeys,
        command: &str,
        change: KeyChange,
    ) -> Result<(), String> {
        let keys = match change {
            KeyChange::Use(key) => vec![key],
            KeyChange::Remove => Vec::new(),
            KeyChange::Reset => default_keys(command),
        };
        keys.iter().try_for_each(|key| self.check(command, key))?;
        if keys == default_keys(command) {
            changed.remove(command);
        } else {
            changed.insert(command.into(), keys.iter().map(Chord::to_string).collect());
        }
        Ok(())
    }
}

impl Default for Bindings {
    fn default() -> Self {
        Self::new(&ChangedKeys::new()).0
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn chord(text: &str) -> Chord {
        Chord::parse(text).unwrap()
    }

    #[test]
    fn reads_and_writes_keys() {
        for text in ["F5", "Ctrl+Z", "Alt+Shift+Right", "Ctrl++", "Shift+F8", "Ctrl+PageUp"] {
            assert_eq!(chord(text).to_string(), text);
        }
        assert_eq!(chord("ctrl+shift+z"), chord("Shift+Ctrl+Z"));
        assert_eq!(Chord::new("Z", true, false, false), Chord::parse("Ctrl+Shift+Z"));
        assert_eq!(Chord::new("?", true, false, true), Chord::parse("Ctrl+?"));
        assert_eq!(chord("F20"), chord("Shift+F8"));
        for text in ["", "Ctrl+", "F25", "F0", "Hyper+X", "Ctrl+Nothing"] {
            assert_eq!(Chord::parse(text), None, "{text}");
        }
    }

    #[test]
    fn default_keys_are_usable() {
        let commands: Vec<_> = list_commands().map(|(command, _)| command).collect();
        let mut used: Vec<Chord> = Vec::new();
        for (command, texts) in DEFAULT_KEYS {
            assert!(commands.contains(command), "{command}");
            assert_eq!(default_keys(command).len(), texts.len(), "{command}");
            for key in default_keys(command) {
                assert!(!used.contains(&key), "{key}");
                assert!(*command == STOP || key.find_reason_against().is_none(), "{key}");
                used.push(key);
            }
        }
        let unique: std::collections::BTreeSet<_> = commands.iter().collect();
        assert_eq!(unique.len(), commands.len());
    }

    /// Scenario: A command gets another key
    #[test]
    fn changes_keys() {
        let mut changed = ChangedKeys::new();
        let use_key = |key| KeyChange::Use(chord(key));
        Bindings::default().change(&mut changed, "copy", use_key("Ctrl+D")).unwrap();
        let (bindings, problems) = Bindings::new(&changed);
        assert!(problems.is_empty());
        assert_eq!(bindings.find_command(&chord("Ctrl+D")), Some("copy"));
        assert_eq!(bindings.find_command(&chord("F5")), None);
        // The old key is free for another command now.
        bindings.change(&mut changed, "swap", use_key("F5")).unwrap();
        let (bindings, _) = Bindings::new(&changed);
        assert_eq!(bindings.find_command(&chord("F5")), Some("swap"));
        // So the default key cannot come back before it is free again.
        assert!(bindings.change(&mut changed, "copy", KeyChange::Reset).is_err());
        bindings.change(&mut changed, "swap", KeyChange::Reset).unwrap();
        let (bindings, _) = Bindings::new(&changed);
        bindings.change(&mut changed, "copy", KeyChange::Reset).unwrap();
        assert!(changed.is_empty());
    }

    /// Scenario: A command without a key
    #[test]
    fn removes_keys() {
        let mut changed = ChangedKeys::new();
        Bindings::default().change(&mut changed, "trash", KeyChange::Remove).unwrap();
        let (bindings, problems) = Bindings::new(&changed);
        assert!(problems.is_empty());
        assert_eq!(bindings.first_key("trash"), None);
        assert_eq!(bindings.find_command(&chord("Delete")), None);
    }

    /// Scenario: A key that is in use or needed
    #[test]
    fn refuses_keys() {
        let (bindings, mut changed) = (Bindings::default(), ChangedKeys::new());
        for key in ["F9", "F6", "a", "Enter", "Shift+Up", "Ctrl+C", "Ctrl+M", "Alt+Escape"] {
            let change = KeyChange::Use(chord(key));
            assert!(bindings.change(&mut changed, "copy", change).is_err(), "{key}");
        }
        assert!(changed.is_empty());
    }

    /// Scenario: Keys written by hand
    #[test]
    fn reports_unusable_keys() {
        let lines = [
            ("copy", vec!["Ctrl+D", "F11"]),
            ("swap", vec!["Ctrl+D", "Ctrl+Z"]),
            ("history", vec!["F9", "Ctrl+Nothing"]),
            ("stop", vec!["F2"]),
            ("fly", vec!["F3"]),
        ];
        let lines = lines.map(|(command, keys)| {
            (command.to_string(), keys.into_iter().map(String::from).collect())
        });
        let (bindings, problems) = Bindings::new(&ChangedKeys::from(lines));
        assert_eq!(problems.len(), 5, "{problems:?}");
        let found = |key| bindings.find_command(&chord(key));
        assert_eq!((found("Ctrl+D"), found("F11")), (Some("copy"), Some("copy")));
        // A chosen key goes before a default one.
        assert_eq!(found("Ctrl+Z"), Some("swap"));
        assert_eq!(found("Ctrl+C"), Some("stop"));
        assert_eq!(found("F9"), None);
    }
}
