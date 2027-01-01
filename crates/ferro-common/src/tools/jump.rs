//! Finding a name while its letters are typed.

/// What a key does while the person looks for a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Add(char),
    Shorten,
    Next,
    Previous,
}

/// The text that the person has typed so far.
#[derive(Debug, Default)]
pub struct Jump(String);

impl Jump {
    /// What the panel shows, so that the person sees where the letters go.
    pub fn describe(&self) -> String {
        format!("Jump to: {}", self.0)
    }

    /// Returns which name gets the cursor, or nothing if it stays. `at` is the one that has it.
    pub fn follow(&mut self, step: Step, names: &[&str], at: Option<usize>) -> Option<usize> {
        let mut text = self.0.clone();
        match step {
            Step::Add(letter) => text.push(letter),
            // Without a letter there is nothing to look for.
            Step::Shorten if text.pop().is_none() || text.is_empty() => {
                self.0 = text;
                return None;
            }
            _ => {}
        }
        let hits = find_hits(names, &text);
        let first = *hits.first()?;
        self.0 = text;
        let place = hits.iter().position(|hit| Some(*hit) == at);
        Some(match (step, place) {
            (Step::Next, Some(place)) => hits[(place + 1) % hits.len()],
            (Step::Previous, place) => {
                hits[place.unwrap_or(0).checked_sub(1).unwrap_or(hits.len() - 1)]
            }
            _ => first,
        })
    }
}

/// The names that start with the text, and then the ones that only contain it.
fn find_hits(names: &[&str], text: &str) -> Vec<usize> {
    let text = fold(text);
    let (mut starting, mut containing) = (Vec::new(), Vec::new());
    for (index, name) in names.iter().enumerate() {
        match fold(name).find(&text) {
            Some(0) => starting.push(index),
            Some(_) => containing.push(index),
            None => {}
        }
    }
    starting.append(&mut containing);
    starting
}

/// Letter by letter, because some letters are written differently at the end of a word.
fn fold(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: [&str; 5] = ["my report", "Notes.txt", "old notes", "report.pdf", "ΟΔΟΣ"];

    fn type_text(jump: &mut Jump, text: &str) -> Option<usize> {
        text.chars().map(|c| jump.follow(Step::Add(c), &NAMES, None)).last().flatten()
    }

    #[test]
    fn typing() {
        let mut jump = Jump::default();
        // The start of a name goes before a name that only contains the text.
        assert_eq!(type_text(&mut jump, "rep"), Some(3));
        assert_eq!(jump.follow(Step::Add('x'), &NAMES, Some(3)), None);
        assert_eq!(jump.describe(), "Jump to: rep");
        assert_eq!(type_text(&mut Jump::default(), "D NO"), Some(2));
        assert_eq!(type_text(&mut Jump::default(), "οδοσ"), Some(4));
        assert_eq!(jump.follow(Step::Add('a'), &[], None), None);
    }

    #[test]
    fn other_hits() {
        let mut jump = Jump::default();
        assert_eq!(type_text(&mut jump, "no"), Some(1));
        let mut go = |step, at| jump.follow(step, &NAMES, at);
        assert_eq!(go(Step::Next, Some(1)), Some(2));
        assert_eq!(go(Step::Next, Some(2)), Some(1));
        assert_eq!(go(Step::Previous, Some(1)), Some(2));
        assert_eq!(go(Step::Previous, Some(2)), Some(1));
        // Another program removed the name with the cursor.
        assert_eq!(go(Step::Next, None), Some(1));
    }

    #[test]
    fn shorten() {
        let mut jump = Jump::default();
        type_text(&mut jump, "ol");
        assert_eq!(jump.follow(Step::Shorten, &NAMES, Some(2)), Some(2));
        assert_eq!(jump.follow(Step::Shorten, &NAMES, Some(2)), None);
        assert_eq!(jump.follow(Step::Shorten, &NAMES, Some(2)), None);
        assert_eq!(jump.describe(), "Jump to: ");
    }
}
