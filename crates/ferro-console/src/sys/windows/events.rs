//! Keys from a console of Windows. They need some care: keys report their release too, AltGr looks
//! like Ctrl with Alt, and pasted text looks like somebody who types very fast.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

/// Nobody presses keys faster than this, not even several at once.
const SHORTEST_PRESS: Duration = Duration::from_millis(25);
/// Two keys can go down together. More at once were pasted.
const LEAST_PASTED: usize = 3;
/// A long text can arrive in parts.
const LONGEST_GAP: Duration = Duration::from_millis(20);

/// Keys, the mouse and pasted text.
pub struct Events {
    ready: VecDeque<Event>,
    keyboard: Keyboard,
    /// When no key was waiting for the last time.
    idle: Instant,
    pasted: Option<Instant>,
}

impl Events {
    pub fn new() -> Self {
        Self {
            ready: VecDeque::new(),
            keyboard: Keyboard::default(),
            idle: Instant::now(),
            pasted: None,
        }
    }

    pub fn is_ready(&mut self) -> std::io::Result<bool> {
        if !self.ready.is_empty() || event::poll(Duration::ZERO)? {
            return Ok(true);
        }
        self.idle = Instant::now();
        Ok(false)
    }

    /// Sleeps until a key is pressed, the size changes or the time is over.
    pub fn wait(&mut self, time: Duration) -> std::io::Result<()> {
        event::poll(time)?;
        self.idle = Instant::now();
        Ok(())
    }

    /// The next one, if it is there already.
    pub fn next(&mut self) -> std::io::Result<Option<Event>> {
        if self.ready.is_empty() {
            self.read_all()?;
        }
        Ok(self.ready.pop_front())
    }

    /// Drops what was pressed for something else.
    pub fn forget(&mut self) {
        self.ready.clear();
    }

    fn read_all(&mut self) -> std::io::Result<()> {
        let (mut events, mut time, mut gap) = (Vec::new(), self.idle.elapsed(), Duration::ZERO);
        // Parts of a text that follow each other belong together, even a single last line break.
        if self.pasted.is_some_and(|end| end.elapsed() < 4 * LONGEST_GAP) {
            time = Duration::ZERO;
        } else {
            self.pasted = None;
        }
        let least = if self.pasted.is_some() { 1 } else { LEAST_PASTED };
        let mut text = None;
        while event::poll(gap)? {
            if let Some(event) = self.keyboard.read(event::read()?) {
                events.push(event);
                text = find_pasted_text(&events, time, least);
            }
            gap = if text.is_some() { LONGEST_GAP } else { Duration::ZERO };
        }
        self.idle = Instant::now();
        match text {
            Some(text) => {
                self.pasted = Some(self.idle);
                self.ready.push_back(Event::Paste(text));
            }
            None => self.ready.extend(events),
        }
        Ok(())
    }
}

/// The text of keys that arrived in this time, if no person can type so fast. Otherwise a pasted
/// line break would run a command.
fn find_pasted_text(events: &[Event], time: Duration, least: usize) -> Option<String> {
    let text: String = events.iter().map(read_letter).collect::<Option<_>>()?;
    (events.len() >= least && time < SHORTEST_PRESS * events.len() as u32).then_some(text)
}

fn read_letter(event: &Event) -> Option<char> {
    let Event::Key(key) = event else { return None };
    if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
        return None;
    }
    match key.code {
        KeyCode::Char(c) => Some(c),
        KeyCode::Enter => Some('\n'),
        KeyCode::Tab => Some('\t'),
        _ => None,
    }
}

/// Makes the keys look like the ones of other systems.
#[derive(Default)]
struct Keyboard {
    /// Letters that were pressed and not released yet.
    held: usize,
    last: Option<char>,
}

impl Keyboard {
    fn read(&mut self, event: Event) -> Option<Event> {
        match event {
            Event::Key(key) if key.kind == KeyEventKind::Release => {
                self.read_release(key).map(Event::Key)
            }
            Event::Key(key) => {
                self.count_press(key.code);
                Some(Event::Key(without_alt_gr(key)))
            }
            Event::FocusLost => {
                // The releases go to another window now.
                *self = Self::default();
                None
            }
            Event::FocusGained => None,
            event => Some(event),
        }
    }

    fn count_press(&mut self, code: KeyCode) {
        if let KeyCode::Char(c) = code {
            // A key that is held down repeats only its press.
            self.held += usize::from(self.last != Some(c));
            self.last = Some(c);
        }
    }

    /// A letter that the keyboard does not have comes only as a release: from Alt with a number,
    /// or from a pasted text.
    fn read_release(&mut self, key: KeyEvent) -> Option<KeyEvent> {
        let KeyCode::Char(c) = key.code else { return None };
        self.last = None;
        if self.held > 0 {
            self.held -= 1;
            return None;
        }
        let is_typed = !c.is_ascii() && !key.modifiers.contains(KeyModifiers::CONTROL);
        is_typed.then(|| KeyEvent::new(key.code, KeyModifiers::NONE))
    }
}

/// AltGr makes letters like `@` and `ą`. Windows says that Ctrl and Alt are held then. A plain
/// letter or digit really has both, because AltGr would have changed it.
fn without_alt_gr(mut key: KeyEvent) -> KeyEvent {
    let both = KeyModifiers::CONTROL | KeyModifiers::ALT;
    if let KeyCode::Char(c) = key.code
        && key.modifiers.contains(both)
        && !c.is_ascii_alphanumeric()
        && c != ' '
    {
        key.modifiers.remove(both);
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: KeyModifiers = KeyModifiers::NONE;

    fn press(c: char, modifiers: KeyModifiers) -> Event {
        Event::Key(KeyEvent::new(KeyCode::Char(c), modifiers))
    }

    fn release(c: char) -> Event {
        let kind = KeyEventKind::Release;
        Event::Key(KeyEvent::new_with_kind(KeyCode::Char(c), NONE, kind))
    }

    #[test]
    fn a_key_counts_once() {
        let mut keyboard = Keyboard::default();
        assert_eq!(keyboard.read(press('é', NONE)), Some(press('é', NONE)));
        assert_eq!(keyboard.read(press('é', NONE)), Some(press('é', NONE)), "held down");
        assert_eq!(keyboard.read(release('é')), None);
        // Shift was released first, so the release has another letter.
        keyboard.read(press('2', KeyModifiers::SHIFT));
        assert_eq!(keyboard.read(release('é')), None);
        // This letter is not on the keyboard.
        assert_eq!(keyboard.read(release('ł')), Some(press('ł', NONE)));
        // The press belonged to a command that has just ended.
        assert_eq!(keyboard.read(release('q')), None);
    }

    #[test]
    fn alt_gr() {
        let both = KeyModifiers::CONTROL | KeyModifiers::ALT;
        let mut keyboard = Keyboard::default();
        for c in ['@', '\\', '|', '€', 'ą', '{'] {
            assert_eq!(keyboard.read(press(c, both)), Some(press(c, NONE)));
        }
        assert_eq!(
            keyboard.read(press('Ą', both | KeyModifiers::SHIFT)),
            Some(press('Ą', KeyModifiers::SHIFT))
        );
        assert_eq!(keyboard.read(press('a', both)), Some(press('a', both)));
        let control = KeyModifiers::CONTROL;
        assert_eq!(keyboard.read(press('ä', control)), Some(press('ä', control)));
    }

    /// Scenario: Pasted text
    #[test]
    fn pasted_text() {
        let enter = Event::Key(KeyEvent::from(KeyCode::Enter));
        let keys = [press('l', NONE), press('s', NONE), enter];
        let find = |keys: &[Event], milliseconds| {
            find_pasted_text(keys, Duration::from_millis(milliseconds), LEAST_PASTED)
        };
        assert_eq!(find(&keys, 10).as_deref(), Some("ls\n"));
        assert_eq!(find(&keys[..2], 10), None, "two keys at once");
        assert_eq!(find(&keys, 200), None, "typed while Ferro was busy");
        let mixed = [press('a', NONE), press('c', KeyModifiers::CONTROL), press('b', NONE)];
        assert_eq!(find(&mixed, 0), None);
    }
}
