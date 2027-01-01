//! Version, licence and release notes. They are part of the program, so that they always fit it.

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const LICENCE: &str = include_str!("../../../LICENSE");
const NOTES: &str = include_str!("../../../RELEASE-NOTES.md");

/// One page of the window about Ferro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Notes,
    Licence,
}

impl Page {
    pub fn name(self) -> &'static str {
        match self {
            Self::Notes => "Release notes",
            Self::Licence => "Licence",
        }
    }

    pub fn other(self) -> Self {
        match self {
            Self::Notes => Self::Licence,
            Self::Licence => Self::Notes,
        }
    }

    pub fn text(self) -> String {
        match self {
            // The first line repeats the name of the page.
            Self::Notes => plain(NOTES.split_once('\n').map_or(NOTES, |(_, rest)| rest)),
            Self::Licence => plain(LICENCE),
        }
    }
}

/// `Ferro 0.1.0`
pub fn title() -> String {
    format!("Ferro {VERSION}")
}

/// `MIT licence. Copyright (c) …`
pub fn summary() -> String {
    let owner = LICENCE.lines().find(|line| line.starts_with("Copyright")).unwrap_or_default();
    format!("MIT licence. {owner}")
}

/// The answer to `--version` and `--help`.
pub fn usage(program: &str) -> String {
    let usage = format!("Usage: {program} [LEFT FOLDER] [RIGHT FOLDER]");
    format!("{}, a two-panel file manager\n{}\n{usage}", title(), summary())
}

/// Simple Markdown as text: one line for each paragraph, heading and list item.
fn plain(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in text.trim().lines() {
        let line = line.trim_end().replace(['`', '*'], "");
        let starts = line.starts_with(['#', '-']) || line.is_empty();
        match lines.last_mut() {
            Some(last) if !starts && !last.is_empty() => {
                last.push(' ');
                last.push_str(line.trim_start());
            }
            _ => lines.push(match line.strip_prefix('-') {
                Some(item) => format!("•{item}"),
                None => line.trim_start_matches('#').trim_start().to_string(),
            }),
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Scenario: Version, licence and notes
    #[test]
    fn pages() {
        // A person can write the notes of the next version before its release.
        assert!(Page::Notes.text().lines().any(|line| line == VERSION), "no notes for {VERSION}");
        let licence = Page::Licence.text();
        assert!(licence.starts_with("MIT License\n\nCopyright (c) "));
        assert!(licence.contains("obtaining a copy of this software and associated"));
        assert!(summary().starts_with("MIT licence. Copyright (c) 2"));
        assert!(usage("ferro").starts_with(&format!("Ferro {VERSION}, ")));
    }

    #[test]
    fn markdown() {
        let text = "## 1.0\n\nOne\ntwo `three`.\n\n### New\n\n- A **b**\n  c\n- D\n";
        assert_eq!(plain(text), "1.0\n\nOne two three.\n\nNew\n\n• A b c\n• D");
    }
}
