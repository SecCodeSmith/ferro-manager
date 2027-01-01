//! One line of text that can be edited.

use ferro_remote::Zeroizing;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::text::Span;

use crate::sys::SEPARATORS;

/// The columns that a text needs in the terminal.
pub fn width(text: &str) -> usize {
    Span::raw(text).width()
}

/// Shows control characters as `?`, so that a file name can never send commands to the terminal.
pub fn clean(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { '?' } else { c }).collect()
}

/// Shortens a text in the middle: the start and the end of a name tell the most.
pub fn shorten(text: &str, columns: usize) -> String {
    if width(text) <= columns {
        return text.to_string();
    }
    if columns == 0 {
        return String::new();
    }
    let (chars, room) = (text.chars().collect::<Vec<_>>(), columns - 1);
    let fit = |chars: &mut dyn Iterator<Item = &char>, room: usize| {
        let (mut part, mut used) = (Vec::new(), 0);
        for c in chars {
            used += width(c.encode_utf8(&mut [0; 4]));
            if used > room {
                break;
            }
            part.push(*c);
        }
        part
    };
    let end = fit(&mut chars.iter().rev(), room / 2);
    let start = fit(&mut chars.iter(), room - room / 2);
    start.into_iter().chain(['…']).chain(end.into_iter().rev()).collect()
}

/// The text is wiped from memory afterwards, because it can be a password.
pub struct Input {
    text: Zeroizing<String>,
    /// Bytes before the cursor.
    at: usize,
}

impl Input {
    pub fn new(text: &str) -> Self {
        let mut input = Self { text: Zeroizing::new(String::with_capacity(512)), at: 0 };
        input.set(text);
        input
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn set(&mut self, text: &str) {
        self.text.clear();
        self.at = 0;
        self.insert(text);
    }

    /// Bytes before the cursor.
    pub fn cursor(&self) -> usize {
        self.at
    }

    /// Another text, with the cursor after this many bytes.
    pub fn replace(&mut self, text: &str, cursor: usize) {
        self.set(text);
        self.at = cursor;
    }

    pub fn insert(&mut self, text: &str) {
        // A pasted line break must not press Enter.
        for c in text.chars() {
            let c = if c.is_control() { ' ' } else { c };
            self.text.insert(self.at, c);
            self.at += c.len_utf8();
        }
    }

    fn before(&self) -> usize {
        self.text[..self.at].chars().next_back().map_or(0, char::len_utf8)
    }

    fn after(&self) -> usize {
        self.text[self.at..].chars().next().map_or(0, char::len_utf8)
    }

    /// Edits the text. Returns whether the key was used.
    pub fn key(&mut self, key: KeyEvent) -> bool {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let other = key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        match key.code {
            KeyCode::Char('w') if control => {
                let ends_word = |c: char| c == ' ' || SEPARATORS.contains(&c);
                let start = self.text[..self.at].trim_end().rfind(ends_word).map_or(0, |i| i + 1);
                let start = if start == self.at { 0 } else { start };
                self.text.replace_range(start..self.at, "");
                self.at = start;
            }
            KeyCode::Char(c) if !other => self.insert(c.encode_utf8(&mut [0; 4])),
            _ if other => return false,
            KeyCode::Backspace => {
                self.at -= self.before();
                self.delete();
            }
            KeyCode::Delete => self.delete(),
            KeyCode::Left => self.at -= self.before(),
            KeyCode::Right => self.at += self.after(),
            KeyCode::Home => self.at = 0,
            KeyCode::End => self.at = self.text.len(),
            _ => return false,
        }
        true
    }

    fn delete(&mut self) {
        let end = self.at + self.after();
        self.text.replace_range(self.at..end, "");
    }

    /// The part around the cursor that fits, and the column of the cursor in it.
    pub fn view(&self, columns: usize, secret: bool) -> (String, u16) {
        let show = |text: &str| match secret {
            true => "•".repeat(text.chars().count()),
            false => text.to_string(),
        };
        let (mut left, right) = (show(&self.text[..self.at]), show(&self.text[self.at..]));
        while width(&left) >= columns.max(1) {
            left.remove(0);
        }
        let column = width(&left) as u16;
        left.push_str(&right);
        while width(&left) > columns {
            left.pop();
        }
        (left, column)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing() {
        let press = |input: &mut Input, code| input.key(KeyEvent::new(code, KeyModifiers::NONE));
        let mut input = Input::new("äb");
        for code in [KeyCode::Left, KeyCode::Left, KeyCode::Char('x'), KeyCode::Delete] {
            assert!(press(&mut input, code));
        }
        assert_eq!(input.text(), "xb");
        press(&mut input, KeyCode::End);
        press(&mut input, KeyCode::Backspace);
        assert_eq!((input.text(), input.view(10, true)), ("x", ("•".into(), 1)));
        input.set("cd /usr/share");
        input.key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
        assert_eq!(input.text(), "cd /usr/");
        input.set("0123456789");
        assert_eq!(input.view(5, false), ("6789".into(), 4));
    }

    #[test]
    fn texts() {
        assert_eq!(clean("a\x1b[2Jb\n"), "a?[2Jb?");
        assert_eq!(shorten("holiday-in-norway.jpg", 11), "holid…y.jpg");
        assert_eq!(shorten("日本語日本語", 5), "日…語");
        assert_eq!(shorten("abc", 0), "");
    }
}
