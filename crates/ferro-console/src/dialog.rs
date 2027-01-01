//! Questions, messages and forms.

use std::path::PathBuf;
use std::rc::Rc;

use ferro_common::ask::Look;
use ferro_common::bindings::Chord;
use ratatui::crossterm::event::{KeyCode, KeyEvent};

use crate::app::App;
use crate::input::Input;

/// What a button does. It gets the closed dialog, to read the fields or to show it again.
type Call = Rc<dyn Fn(&mut App, Dialog)>;
/// What a key does in a dialog that waits for one.
type KeyCall = Rc<dyn Fn(&mut App, Dialog, Chord)>;

pub struct Button {
    pub name: String,
    pub look: Look,
    call: Call,
}

pub enum Field {
    Text {
        name: String,
        input: Input,
        hint: String,
        secret: bool,
    },
    Check {
        name: String,
        on: bool,
    },
    /// One of several values.
    Choice {
        name: String,
        values: Vec<String>,
        at: usize,
    },
    /// Rows with a name and a remark. One is chosen.
    List {
        rows: Vec<(String, String)>,
        at: usize,
    },
    /// Rows with a key and what it does, one line each. `at` is the first visible one.
    Table {
        rows: Vec<(String, String)>,
        at: usize,
    },
    /// Rows only for reading. `at` is the first visible one.
    Facts {
        rows: Vec<(String, String)>,
        at: usize,
    },
}

/// The first button is the one that changes nothing: Escape presses it.
pub struct Dialog {
    pub id: u64,
    pub title: String,
    pub text: String,
    pub error: String,
    pub fields: Vec<Field>,
    pub buttons: Vec<Button>,
    /// Fields first, then buttons.
    pub focus: usize,
    capture: Option<KeyCall>,
}

impl Dialog {
    pub fn new(title: &str, text: &str) -> Self {
        Self {
            id: 0,
            title: title.into(),
            text: text.into(),
            error: String::new(),
            fields: Vec::new(),
            buttons: Vec::new(),
            focus: 0,
            capture: None,
        }
    }

    pub fn table(self, rows: Vec<(String, String)>) -> Self {
        self.field(Field::Table { rows, at: 0 })
    }

    /// A long text that can be scrolled.
    pub fn page(self, text: &str) -> Self {
        let lines = crate::draw::wrap(text, 58);
        self.field(Field::Table {
            rows: lines.into_iter().map(|l| (String::new(), l)).collect(),
            at: 0,
        })
    }

    pub fn field(mut self, field: Field) -> Self {
        self.fields.push(field);
        self
    }

    pub fn text(self, name: &str, value: &str, hint: &str) -> Self {
        let input = Input::new(value);
        self.field(Field::Text { name: name.into(), input, hint: hint.into(), secret: false })
    }

    pub fn secret(self, name: &str) -> Self {
        let (name, input) = (name.into(), Input::new(""));
        self.field(Field::Text { name, input, hint: String::new(), secret: true })
    }

    pub fn check(self, name: &str, on: bool) -> Self {
        self.field(Field::Check { name: name.into(), on })
    }

    pub fn choice(self, name: &str, values: Vec<String>, at: usize) -> Self {
        self.field(Field::Choice { name: name.into(), values, at })
    }

    /// Without rows there is no list.
    pub fn list(self, rows: Vec<(String, String)>, at: usize) -> Self {
        if rows.is_empty() { self } else { self.field(Field::List { rows, at }) }
    }

    pub fn facts(self, rows: impl Iterator<Item = (String, String)>) -> Self {
        let rows: Vec<_> = rows.collect();
        if rows.is_empty() { self } else { self.field(Field::Facts { rows, at: 0 }) }
    }

    pub fn button(
        mut self,
        name: &str,
        look: Look,
        call: impl Fn(&mut App, Dialog) + 'static,
    ) -> Self {
        self.buttons.push(Button { name: name.into(), look, call: Rc::new(call) });
        self
    }

    /// Takes the next key that does not move in the dialog.
    pub fn capture(self, call: impl Fn(&mut App, Dialog, Chord) + 'static) -> Self {
        Self { capture: Some(Rc::new(call)), ..self }
    }

    /// What the dialog does with this key, if it waits for one.
    pub fn captured(&self, key: &Chord) -> Option<KeyCall> {
        self.capture.clone().filter(|_| !key.moves_in_window())
    }

    /// A button that only closes the dialog.
    pub fn close(self, name: &str, look: Look) -> Self {
        self.button(name, look, |_, _| {})
    }

    /// The first field gets the focus, or the expected button.
    pub fn start(self) -> Self {
        let field = self.fields.iter().position(|field| !matches!(field, Field::Facts { .. }));
        match field {
            Some(focus) => Self { focus, ..self },
            None => self.start_main(),
        }
    }

    /// The expected button gets the focus. It is never a dangerous one.
    pub fn start_main(mut self) -> Self {
        let main = self.buttons.iter().position(|button| button.look == Look::Main).unwrap_or(0);
        self.focus = self.fields.len() + main;
        self
    }

    /// Gives the first button the focus, for questions that need a careful look.
    pub fn start_safe(mut self) -> Self {
        self.focus = self.fields.len();
        self
    }

    // ----- Reading the fields -----

    pub fn value(&self, index: usize) -> &str {
        match self.fields.get(index) {
            Some(Field::Text { input, .. }) => input.text(),
            _ => "",
        }
    }

    pub fn is_on(&self, index: usize) -> bool {
        matches!(self.fields.get(index), Some(Field::Check { on: true, .. }))
    }

    pub fn chosen(&self, index: usize) -> usize {
        match self.fields.get(index) {
            Some(Field::Choice { at, .. } | Field::List { at, .. }) => *at,
            _ => 0,
        }
    }

    // ----- Keys -----

    pub fn focused_button(&self) -> Option<usize> {
        self.focus.checked_sub(self.fields.len())
    }

    pub fn paste(&mut self, text: &str) {
        if let Some(Field::Text { input, .. }) = self.fields.get_mut(self.focus) {
            input.insert(text);
        }
    }

    /// Handles a key. Returns the button that was pressed.
    pub fn key(&mut self, key: KeyEvent) -> Option<usize> {
        let all = self.fields.len() + self.buttons.len();
        let on_button = self.focused_button();
        if let Some(Field::Text { input, .. }) = self.fields.get_mut(self.focus)
            && input.key(key)
        {
            return None;
        }
        match (key.code, self.fields.get_mut(self.focus)) {
            (KeyCode::Esc, _) => return Some(0),
            (KeyCode::Tab, _) => self.focus = (self.focus + 1) % all,
            (KeyCode::BackTab, _) => self.focus = (self.focus + all - 1) % all,
            (KeyCode::Enter, _) => {
                let main = || self.buttons.iter().position(|button| button.look == Look::Main);
                return on_button.or_else(main);
            }
            (KeyCode::Char(' '), Some(Field::Check { on, .. })) => *on = !*on,
            (KeyCode::Left | KeyCode::Right | KeyCode::Char(' '), Some(field)) => {
                if let Field::Choice { values, at, .. } = field {
                    let step = if key.code == KeyCode::Left { values.len() - 1 } else { 1 };
                    *at = (*at + step) % values.len();
                }
            }
            (
                code,
                Some(
                    Field::List { rows, at }
                    | Field::Facts { rows, at }
                    | Field::Table { rows, at },
                ),
            ) if moved(code, *at, rows.len()).is_some_and(|to| to != *at) => {
                *at = moved(code, *at, rows.len()).unwrap_or(0);
            }
            (KeyCode::Left | KeyCode::Up, _) if self.focus > 0 => self.focus -= 1,
            (KeyCode::Right | KeyCode::Down, _) if self.focus + 1 < all => self.focus += 1,
            (KeyCode::Char(' '), None) => return on_button,
            _ => {}
        }
        None
    }

    /// What a button does, without running it yet.
    pub fn call(&self, button: usize) -> Option<Call> {
        self.buttons.get(button).map(|button| Rc::clone(&button.call))
    }
}

/// Where a key leads in a list.
pub fn moved(code: KeyCode, at: usize, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match code {
        KeyCode::Up => at.saturating_sub(1),
        KeyCode::Down => (at + 1).min(last),
        KeyCode::PageUp => at.saturating_sub(10),
        KeyCode::PageDown => (at + 10).min(last),
        KeyCode::Home => 0,
        KeyCode::End => last,
        _ => return None,
    })
}

/// The names of paths, for a choice.
pub fn names(paths: &[PathBuf]) -> Vec<String> {
    paths.iter().map(|path| ferro_common::format::name(path)).collect()
}
