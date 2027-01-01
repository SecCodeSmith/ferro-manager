//! Names that Windows cannot store, and paths of a server in a Windows `Path`.
//!
//! `Path` reads `\` as a separator and `C:` at the beginning as a drive. A server allows both in a
//! name. So both are stored as characters without a meaning, in the same way as in WSL and Cygwin.

/// Stands for `:` after the first letter.
const COLON: char = '\u{f03a}';
/// Stands for something that `ssh2` cannot send from Windows, such as `\`.
pub(crate) const UNUSABLE: char = '\u{f05c}';

/// Why Windows cannot store a name, or would read it as something else.
pub(crate) fn find_problem(name: &str) -> Option<&'static str> {
    if matches!(name, "" | "." | "..") {
        return Some("it is empty or only dots");
    }
    if name.contains(|c: char| c < ' ' || r#"<>:"/\|?*"#.contains(c)) {
        return Some(r#"it has one of the characters < > : " / \ | ? * or a control character"#);
    }
    if name.ends_with(['.', ' ']) {
        return Some("it ends with a dot or a space");
    }
    // `CON.txt` and `con .txt` are the console as well.
    let start = name.split('.').next().unwrap_or(name).trim_end().to_uppercase();
    let is_numbered = ["COM", "LPT"].iter().any(|device| {
        let number = start.strip_prefix(device).unwrap_or_default();
        number.chars().count() == 1 && number.contains(|c| "0123456789¹²³".contains(c))
    });
    if is_numbered || ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&start.as_str()) {
        return Some("it is the name of a device");
    }
    None
}

/// Splits `C:rest` into the letter and `rest`.
fn split_drive(name: &str, colon: char) -> Option<(&str, &str)> {
    let (letter, rest) = name.split_at_checked(1)?;
    letter.starts_with(|c: char| c.is_ascii_alphabetic()).then_some(())?;
    Some((letter, rest.strip_prefix(colon)?))
}

/// One name of a server, safe for `Path`.
pub(crate) fn store_name(name: &str) -> String {
    let name = name.replace('\\', &UNUSABLE.to_string());
    if let Some((letter, rest)) = split_drive(&name, ':') {
        return format!("{letter}{COLON}{rest}");
    }
    // It would be sent as a colon, which is another item.
    match split_drive(&name, COLON) {
        Some((letter, rest)) => format!("{letter}{UNUSABLE}{rest}"),
        None => name,
    }
}

/// A whole path of a server, safe for `Path`. It has one slash at the beginning, because two
/// would be a network drive.
pub(crate) fn store_path(path: &str) -> String {
    let names: Vec<_> = path.trim_start_matches('/').split('/').map(store_name).collect();
    let start = if path.starts_with('/') { "/" } else { "" };
    format!("{start}{}", names.join("/"))
}

/// A stored name or path as the server and people know it.
pub(crate) fn restore_path(path: &str) -> String {
    let restore = |name: &str| match split_drive(name, COLON) {
        Some((letter, rest)) => format!("{letter}:{rest}"),
        None => name.to_string(),
    };
    path.split(['/', '\\']).map(restore).collect::<Vec<_>>().join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Scenario: Name that Windows cannot store
    #[test]
    fn names_that_windows_cannot_store() {
        for bad in [
            "",
            ".",
            "..",
            "a:b",
            "a.txt:stream",
            "a.txt::$DATA",
            "C:",
            "C:x",
            r"a\b",
            "a/b",
            "a<b",
            "a>b",
            "a\"b",
            "a|b",
            "a?b",
            "a*b",
            "a\nb",
            "a\0",
            "\u{1f}",
            "end.",
            "end ",
            "...",
            " ",
            "CON",
            "con",
            "Con.txt",
            "NUL.tar.gz",
            "nul .txt",
            "AUX",
            "prn",
            "COM1",
            "com0.log",
            "LPT9",
            "COM²",
            "conin$",
            "CONOUT$",
        ] {
            assert!(find_problem(bad).is_some(), "{bad:?}");
        }
        for good in [
            "a",
            "a.txt",
            ".profile",
            "..a",
            "a..b",
            " a",
            "CONTENT",
            "console.log",
            "COM",
            "COM10",
            "nul2",
            "my con",
            "ą ę.txt",
            "COMx",
            "a'b&c%d",
            "日本",
        ] {
            assert_eq!(find_problem(good), None, "{good:?}");
        }
    }

    /// Scenario: Name that leads to another folder
    #[test]
    fn names_stay_one_name() {
        for name in [r"..\..\x", r"\x", r"C:\x", "C:x", r"\\server\share", "c:", r"a\b"] {
            let stored = store_name(name);
            assert!(!stored.contains('\\') && split_drive(&stored, ':').is_none(), "{stored:?}");
        }
        // These names keep their meaning on the server.
        for name in ["C:x", "a:b", "12:30", "a", "x:", "é:b"] {
            assert_eq!(restore_path(&store_name(name)), name);
        }
        // These cannot be sent, so they must not become the name of another item.
        for name in [r"a\b", "a\u{f03a}b", "a\u{f05c}b"] {
            assert!(store_name(name).contains(UNUSABLE), "{name:?}");
        }
    }

    #[test]
    fn paths_of_a_server() {
        assert_eq!(store_path("/C:/Users/x"), "/C\u{f03a}/Users/x");
        assert_eq!(restore_path("/C\u{f03a}/Users\\x"), "/C:/Users/x");
        assert_eq!(store_path("//srv/data"), "/srv/data");
        assert_eq!(store_path("/"), "/");
        assert_eq!(restore_path("/srv\\a b"), "/srv/a b");
    }
}
