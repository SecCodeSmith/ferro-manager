//! Patterns for names, such as `*.jpg`.

/// One or more patterns with spaces or `;` between them. Large and small letters are the same.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Pattern(Vec<Vec<char>>);

impl Pattern {
    /// `*` stands for any text and `?` for one letter. A space is part of a pattern in quotes.
    pub fn new(text: &str) -> Self {
        let mut parts = vec![String::new()];
        let mut quoted = false;
        for c in text.chars() {
            match c {
                '"' => quoted = !quoted,
                ' ' | ';' if !quoted => parts.push(String::new()),
                c => parts.last_mut().into_iter().for_each(|part| part.push(c)),
            }
        }
        let parts = parts.into_iter().filter(|part| !part.is_empty());
        Self(parts.map(|part| fold(&part)).collect())
    }

    /// Like [`Pattern::new`], but a word without `*` and `?` fits every name that contains it.
    pub fn for_search(text: &str) -> Self {
        let mut all = Self::new(text);
        for part in &mut all.0 {
            if !part.iter().any(|c| matches!(c, '*' | '?')) {
                part.insert(0, '*');
                part.push('*');
            }
        }
        all
    }

    /// Whether one of the patterns fits the whole name. Without a pattern nothing fits.
    pub fn fits(&self, name: &str) -> bool {
        let name = fold(name);
        self.0.iter().any(|pattern| fits(pattern, &name))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Letters without the difference between large and small.
fn fold(text: &str) -> Vec<char> {
    text.chars().flat_map(char::to_lowercase).collect()
}

/// Goes back only to the last `*`, so that no name can make it slow.
fn fits(pattern: &[char], name: &[char]) -> bool {
    let (mut p, mut n) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, n));
                p += 1;
            }
            Some(c) if *c == '?' || *c == name[n] => (p, n) = (p + 1, n + 1),
            _ => match star {
                Some((at, from)) => {
                    star = Some((at, from + 1));
                    (p, n) = (at + 1, from + 1);
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Scenario: Patterns
    #[test]
    fn patterns() {
        let fits = |pattern, name| Pattern::new(pattern).fits(name);
        for (pattern, name) in [
            ("*.jpg", "Holiday.JPG"),
            ("*.jpg *.png", "a.png"),
            ("*.jpg;*.png", "a.png"),
            ("a?c*", "abc"),
            ("*a*b", "xaxbxb"),
            ("\"my file*\"", "My file.txt"),
            ("*", ""),
            ("ÄPFEL", "äpfel"),
        ] {
            assert!(fits(pattern, name), "{pattern} {name}");
        }
        for (pattern, name) in [("", "a"), ("*.jpg", "jpg"), ("a?c", "ac"), ("a", "ab")] {
            assert!(!fits(pattern, name), "{pattern} {name}");
        }
        let long = "a".repeat(5000);
        assert!(!fits(&format!("{}b", "a*".repeat(50)), &long));
    }
}
