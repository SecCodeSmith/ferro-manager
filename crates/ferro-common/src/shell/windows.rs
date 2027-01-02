//! Lines for `cmd.exe`, and trees of programs.

use std::os::windows::process::CommandExt;
use std::path::{Component, MAIN_SEPARATOR_STR, Path, PathBuf, Prefix};
use std::process::{Child, Command, ExitStatus, Stdio};

use winsafe::guard::CloseHandleGuard;
use winsafe::{HPROCESS, HPROCESSLIST, MultiByteToWideChar, co};

use super::{Line, Word};
use crate::sys::system_program;

/// A program of the desktop app must not open a window with a console.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// What Windows itself reports for a program that was ended with Ctrl+C.
const STOPPED: u32 = 0xC000_013A;
/// How long programs with a window can close by themselves.
const GRACE_TIME: u32 = 1000;

pub fn parse_line(line: &str) -> Line {
    let line = line.trim();
    if line.is_empty() {
        return Line::Nothing;
    }
    if is_drive(line) {
        return Line::Go(format!("{line}\\"));
    }
    let run = || Line::Run(line.to_string());
    let Some(rest) = strip_change_folder(line) else { return run() };
    let quoted = rest.strip_prefix('"').and_then(|rest| rest.strip_suffix('"'));
    let name = quoted.unwrap_or(rest);
    // `cd build && make` needs a real shell. The panel stays where it is then. A variable like
    // `%TEMP%` is known only to the shell, with and without quotes.
    let is_hard = |c: char| "\"<>|*?".contains(c) || (quoted.is_none() && "&^".contains(c));
    if name.contains(is_hard) || name.matches('%').count() > 1 {
        return run();
    }
    match name.trim() {
        "" => Line::Home,
        "-" => Line::Back,
        name => Line::Go(name.to_string()),
    }
}

/// `D:` alone.
fn is_drive(text: &str) -> bool {
    matches!(text.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic())
}

/// What follows `cd` or `cd /d`. Like in `cmd`, `cd..` and `cd\` need no space.
fn strip_change_folder(line: &str) -> Option<&str> {
    let strip = |text: &str, start: &str, ends: &[char]| {
        let (head, rest) = text.split_at_checked(start.len())?;
        let is_whole = rest.is_empty() || rest.starts_with(ends);
        (head.eq_ignore_ascii_case(start) && is_whole).then_some(rest.len())
    };
    let cut = |rest: usize| line[line.len() - rest..].trim();
    let rest = cut(strip(line, "cd", &[' ', '.', '\\', '/'])?);
    let other_drive = strip(rest, "/d", &[' ']);
    Some(other_drive.map_or(rest, cut))
}

/// The folder that `cd` means. The paths of servers look like the ones of Linux.
pub fn resolve_folder(text: &str, here: &Path, home: &Path) -> PathBuf {
    if here.has_root() && !here.is_absolute() {
        return resolve_on_server(text, here, home);
    }
    let text = text.replace('/', MAIN_SEPARATOR_STR);
    let path = match text.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('\\') => {
            home.join(rest.trim_start_matches('\\'))
        }
        _ => here.join(&text),
    };
    let mut clean = PathBuf::new();
    for part in path.components() {
        match part {
            // `D:` and `D:x` would depend on a hidden current folder of that drive.
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Disk(letter) => {
                    clean.push(format!("{}:\\", char::from(letter.to_ascii_uppercase())));
                }
                _ => clean.push(prefix.as_os_str()),
            },
            Component::ParentDir => {
                clean.pop();
            }
            Component::CurDir => {}
            other => clean.push(other),
        }
    }
    clean
}

fn resolve_on_server(text: &str, here: &Path, home: &Path) -> PathBuf {
    let [here, home] = [here, home].map(crate::format::server_path);
    let path = match text.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => home + rest,
        _ if text.starts_with('/') => text.to_string(),
        _ => format!("{here}/{text}"),
    };
    let mut clean: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                clean.pop();
            }
            name => clean.push(name),
        }
    }
    format!("/{}", clean.join("/")).into()
}

/// A file name as one word for `cmd`, which it can never read as an option or a command.
pub fn quote_word(name: &str) -> String {
    let name = if name.starts_with('-') { format!(".\\{name}") } else { name.to_string() };
    let plain = |c: char| c.is_alphanumeric() || "._-+~:\\".contains(c);
    if !name.is_empty() && name.chars().all(plain) {
        return name;
    }
    // Between quotes only `%` has a meaning. When it stands outside, the quotes become a part of
    // the name of the variable, and no variable has such a name.
    let word = name.replace('%', "\"%\"");
    // Programs would read a last `\` together with the quote.
    let end = if name.ends_with('\\') { "\\" } else { "" };
    format!("\"{word}{end}\"")
}

/// What a word can be written in.
pub const QUOTES: [char; 1] = ['"'];

/// The word at the end of an unfinished line.
pub fn read_word(line: &str) -> Word {
    let signs = ['"', '&', '|', '<', '>', '^', '%'];
    let mut word = Word::after_cd(line, "cd /d ", &signs)
        .or_else(|| Word::after_cd(line, "cd ", &signs))
        .unwrap_or_else(|| Word::at_end(line, |quote, c, _| quote.is_none() && c == '^'));
    // `cd` of Ferro knows the home folder in quotes too.
    word.is_home |= word.is_for_cd() && word.text.starts_with('~');
    word
}

/// A path as one word. `cmd` does not know the `~` of the home folder, but `cd` of Ferro does.
pub fn quote_path(path: &str, for_cd: bool) -> String {
    if for_cd {
        let plain = |c: char| c.is_alphanumeric() || "._-+~:\\/".contains(c);
        return if path.chars().all(plain) { path.into() } else { format!("\"{path}\"") };
    }
    match path.strip_prefix('~').filter(|rest| rest.starts_with(['/', '\\'])) {
        Some(rest) => quote_word(&format!("{}{rest}", crate::home().display())),
        None => quote_word(path),
    }
}

/// A command that runs a line in the shell of Windows.
pub fn build_command(line: &str, folder: &Path) -> std::io::Result<Command> {
    let folder = find_usable_folder(folder).ok_or_else(|| {
        std::io::Error::other(
            "commands cannot run in a network folder without a drive letter. Connect the share \
             to a letter first, for example with: net use Z: \\\\server\\share",
        )
    })?;
    let shell = std::env::var_os("COMSPEC").map(PathBuf::from).filter(|shell| shell.is_absolute());
    let mut command = Command::new(shell.unwrap_or_else(|| system_program("cmd.exe")));
    // Without the registry (/D) and without `!` as a sign for variables (/V:OFF). With /S only the
    // outer quotes are removed.
    command.raw_arg("/D /V:OFF /S /C").raw_arg(format!("\"{line}\"")).current_dir(folder);
    Ok(command)
}

/// `cmd` would silently work in the folder of Windows if it got the path of a network folder.
fn find_usable_folder(folder: &Path) -> Option<PathBuf> {
    let mut parts = folder.components();
    let Some(Component::Prefix(prefix)) = parts.next() else { return None };
    match prefix.kind() {
        Prefix::Disk(_) => Some(folder.to_path_buf()),
        Prefix::VerbatimDisk(letter) => {
            Some(Path::new(&format!("{}:", char::from(letter))).join(parts.as_path()))
        }
        _ => None,
    }
}

/// The folder for a program that gets a file with its whole path.
pub fn choose_folder(folder: &Path) -> PathBuf {
    find_usable_folder(folder).unwrap_or_else(crate::home)
}

pub fn prepare_group(command: &mut Command) {
    command.creation_flags(CREATE_NO_WINDOW);
}

type Process = CloseHandleGuard<HPROCESS>;

/// A command with everything that it started.
pub struct Group {
    id: u32,
    /// While this is open, Windows gives the number to no other program.
    process: Option<Process>,
}

impl Group {
    pub fn new(child: &Child) -> Self {
        Self { id: child.id(), process: open_process(child.id()) }
    }

    /// Only programs with a window can be asked to end. The others are forced soon.
    pub fn stop(&self, force: bool) {
        let Some(process) = &self.process else { return };
        if force {
            return end_tree(self.id, process);
        }
        let id = self.id;
        let Some(process) = open_process(id) else { return };
        std::thread::spawn(move || {
            ask_to_close(id);
            let _ = process.WaitForSingleObject(Some(GRACE_TIME));
            end_tree(id, &process);
        });
    }
}

fn ask_to_close(id: u32) {
    let mut command = Command::new(system_program("taskkill.exe"));
    command.args(["/T", "/PID", &id.to_string()]).creation_flags(CREATE_NO_WINDOW);
    let _ = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

fn open_process(id: u32) -> Option<Process> {
    let rights =
        co::PROCESS::TERMINATE | co::PROCESS::QUERY_LIMITED_INFORMATION | co::PROCESS::SYNCHRONIZE;
    HPROCESS::OpenProcess(rights, false, id).ok()
}

/// Ends the shell first, so that it cannot go on with the rest of the line.
fn end_tree(id: u32, process: &HPROCESS) {
    let _ = process.TerminateProcess(STOPPED);
    let Some(started) = read_start_time(process) else { return };
    let mut ended = vec![(id, started)];
    // The handles stay open, so that no number is used again meanwhile.
    let mut handles = Vec::new();
    let mut next = 0;
    while let Some((parent, started)) = ended.get(next).copied() {
        next += 1;
        for id in list_children(parent) {
            let Some(child) = open_process(id) else { continue };
            // An older program had another parent with the same number.
            let Some(born) = read_start_time(&child).filter(|born| *born >= started) else {
                continue;
            };
            if ended.iter().all(|(other, _)| *other != id) {
                let _ = child.TerminateProcess(STOPPED);
                ended.push((id, born));
                handles.push(child);
            }
        }
    }
}

fn read_start_time(process: &HPROCESS) -> Option<u64> {
    process.GetProcessTimes().ok().map(|(start, ..)| start.into())
}

fn list_children(parent: u32) -> Vec<u32> {
    let Ok(mut list) = HPROCESSLIST::CreateToolhelp32Snapshot(co::TH32CS::SNAPPROCESS, None) else {
        return Vec::new();
    };
    let all = list.iter_processes().map_while(Result::ok);
    all.filter(|entry| entry.th32ParentProcessID == parent)
        .map(|entry| entry.th32ProcessID)
        .collect()
}

/// Makes UTF-8 of the output. New programs write that already, the others use the letters of the
/// console.
pub(super) struct Decoder {
    /// The start of a letter that has not arrived completely.
    rest: Vec<u8>,
}

impl Decoder {
    pub fn new() -> Self {
        Self { rest: Vec::new() }
    }

    pub fn decode(&mut self, bytes: &[u8]) -> Vec<u8> {
        self.rest.extend(bytes);
        let cut = self.rest.rsplit(|byte| *byte == b'\n').next().unwrap_or_default();
        let cut = match std::str::from_utf8(cut) {
            Err(e) if e.error_len().is_none() => cut.len() - e.valid_up_to(),
            _ => 0,
        };
        let rest = self.rest.split_off(self.rest.len() - cut);
        decode_lines(&std::mem::replace(&mut self.rest, rest))
    }

    pub fn finish(&mut self) -> Vec<u8> {
        decode_lines(&std::mem::take(&mut self.rest))
    }
}

/// Programs in one line of the shell can write in different ways, so every line counts alone.
fn decode_lines(bytes: &[u8]) -> Vec<u8> {
    let decode = |line: &[u8]| match std::str::from_utf8(line) {
        Ok(text) => text.to_string(),
        Err(_) => match MultiByteToWideChar(co::CP::OEMCP, co::MBC::default(), line) {
            Ok(wide) => String::from_utf16_lossy(&wide),
            Err(_) => String::from_utf8_lossy(line).into_owned(),
        },
    };
    bytes.split_inclusive(|byte| *byte == b'\n').map(decode).collect::<String>().into()
}

/// How a command ended, if it did not end well.
pub fn problem(status: ExitStatus) -> Option<String> {
    match status.code() {
        Some(0) => None,
        Some(code) if code as u32 == STOPPED => Some("was stopped".into()),
        // Windows writes the reasons for a crash in this way.
        Some(code) if code < 0 => Some(format!("ended with error 0x{:08X}", code as u32)),
        Some(code) => Some(format!("ended with error {code}")),
        None => Some("ended with an error".into()),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::time::{Duration, Instant};

    use super::super::{News, Running};
    use super::*;

    fn finish(running: &Running) -> (String, ExitStatus) {
        let mut text = Vec::new();
        loop {
            match running.news.recv_timeout(Duration::from_secs(20)).unwrap() {
                News::Output(more) => text.extend(more),
                News::End(status) => return (String::from_utf8(text).unwrap(), status),
            }
        }
    }

    fn run_line(line: &str, folder: &Path) -> (String, ExitStatus) {
        finish(&Running::start(line, folder).unwrap())
    }

    /// Scenario: Change the folder
    #[test]
    fn change_folder() {
        assert_eq!(parse_line("  "), Line::Nothing);
        for line in ["cd", "CD", "cd /d"] {
            assert_eq!(parse_line(line), Line::Home);
        }
        assert_eq!(parse_line("cd -"), Line::Back);
        for (line, folder) in [
            (r" cd  D:\x ", r"D:\x"),
            (r"cd /d D:\x", r"D:\x"),
            (r"CD /D D:\x", r"D:\x"),
            ("D:", r"D:\"),
            ("cd My files", "My files"),
            (r#"cd /d "C:\a & b""#, r"C:\a & b"),
            (r"cd C:\Program Files (x86)", r"C:\Program Files (x86)"),
            ("cd 100%", "100%"),
            ("cd ..", ".."),
            ("cd..", ".."),
            (r"cd\", r"\"),
            (r"cd \\server\share", r"\\server\share"),
            ("cd /home/anna", "/home/anna"),
        ] {
            assert_eq!(parse_line(line), Line::Go(folder.into()), "{line}");
        }
        for line in
            ["cd build && make", "cdrecord x", "cd %TEMP%", r#"cd "%TEMP%""#, "cd \"a", "dir", "ä"]
        {
            assert_eq!(parse_line(line), Line::Run(line.into()));
        }
    }

    #[test]
    fn folders() {
        let to = |text| resolve_folder(text, Path::new(r"C:\srv\web"), Path::new(r"C:\Users\anna"));
        for (text, folder) in [
            ("..", r"C:\srv"),
            (r"..\..\..", r"C:\"),
            ("../x", r"C:\srv\x"),
            (r"\", r"C:\"),
            (r"\x", r"C:\x"),
            (r"~\a\.\b", r"C:\Users\anna\a\b"),
            ("~/a", r"C:\Users\anna\a"),
            ("~", r"C:\Users\anna"),
            ("~x", r"C:\srv\web\~x"),
            ("d:", r"D:\"),
            ("D:x", r"D:\x"),
            (r"D:\a\..", r"D:\"),
            (r"\\server\share\a\..\..", r"\\server\share\"),
            ("//server/share/a", r"\\server\share\a"),
        ] {
            assert_eq!(to(text).as_os_str(), folder, "{text}");
        }
        let share = resolve_folder(r"\x", Path::new(r"\\server\share\a"), Path::new(r"C:\"));
        assert_eq!(share.as_os_str(), r"\\server\share\x");
    }

    #[test]
    fn folders_of_servers() {
        let to = |text| resolve_folder(text, Path::new(r"/srv\web"), Path::new("/home/anna"));
        for (text, folder) in [
            ("..", "/srv"),
            ("../../..", "/"),
            ("a/./b", "/srv/web/a/b"),
            ("~/a", "/home/anna/a"),
            ("~", "/home/anna"),
            ("~x", "/srv/web/~x"),
            ("/etc/", "/etc"),
        ] {
            assert_eq!(to(text).as_os_str(), folder, "{text}");
        }
    }

    /// Scenario: Names as words
    #[test]
    fn words() {
        assert_eq!(quote_word("a.txt"), "a.txt");
        assert_eq!(quote_word(r"C:\a\b.txt"), r"C:\a\b.txt");
        assert_eq!(quote_word("My file"), "\"My file\"");
        assert_eq!(quote_word("-rf"), ".\\-rf");
        assert_eq!(quote_word("/q"), "\"/q\"");
        assert_eq!(quote_word(r"C:\My files\"), r#""C:\My files\\""#);
    }

    /// Prints its last argument, when it is started by the test below.
    #[test]
    fn print_word() {
        if std::env::var_os("FERRO_PRINT_WORD").is_some() {
            let words: Vec<_> = std::env::args().skip_while(|word| word != "--").collect();
            println!("<{}>", words[1..].join("|"));
        }
    }

    /// Scenario: Names as words
    #[test]
    fn words_for_programs() {
        let dir = tempfile::tempdir().unwrap();
        let program = quote_word(std::env::current_exe().unwrap().to_str().unwrap());
        let test = "shell::windows::tests::print_word --exact --nocapture";
        for name in [
            "a b", "a&echo b", "a^b", "a%PATH%b", "%PATH%", "100%", "%%", "a!PATH!", "it's", "-x",
            "ä ö", "(a)", "a;b,c=d", "a|b", "a > b", "^&",
        ] {
            let word = quote_word(name);
            let line = format!("set FERRO_PRINT_WORD=1& {program} {test} -- {word} {word}");
            let (text, _) = run_line(&line, dir.path());
            let name = if name.starts_with('-') { format!(".\\{name}") } else { name.into() };
            assert!(text.contains(&format!("<{name}|{name}>")), "{name}: {text}");
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    /// Scenario: Names as words
    #[test]
    fn words_for_the_shell() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a b", "a&echo b", "a^b", "a%PATH%b", "a!PATH!", "-x", "(a)"] {
            std::fs::write(dir.path().join(name), name).unwrap();
            let (text, status) = run_line(&format!("type {}", quote_word(name)), dir.path());
            // Wine reads a name with `%` as several words, and writes the file twice.
            assert!(text.contains(name) && problem(status).is_none(), "{name}: {text}");
            run_line(&format!("del {}", quote_word(name)), dir.path());
            assert!(!dir.path().join(name).exists(), "{name}");
        }
    }

    /// Scenario: Run a command
    #[test]
    fn run() {
        let dir = tempfile::tempdir().unwrap();
        let (text, status) = run_line("cd& echo wrong>&2& exit 3", dir.path());
        let expected = format!("{}\r\nwrong\r\n", dir.path().display());
        assert_eq!(text, expected);
        assert_eq!(problem(status).unwrap(), "ended with error 3");
        assert_eq!(problem(run_line("echo \"a  b\" c", dir.path()).1), None);
        assert!(Running::start("echo", Path::new(r"C:\does\not\exist")).is_err());
    }

    /// Scenario: Run a command
    #[test]
    fn network_folder() {
        for folder in [r"\\server\share\a", r"\\?\UNC\server\share"] {
            let error = build_command("dir", Path::new(folder)).unwrap_err();
            assert!(error.to_string().contains("network folder"));
            assert_eq!(choose_folder(Path::new(folder)), crate::home());
        }
        assert_eq!(choose_folder(Path::new(r"\\?\C:\a b")).as_os_str(), r"C:\a b");
        assert_eq!(choose_folder(Path::new(r"\\?\C:\")).as_os_str(), r"C:\");
    }

    /// Scenario: A command that wants input
    #[test]
    fn no_input() {
        let (text, _) = run_line("set /p x=& echo done", Path::new(r"C:\"));
        assert_eq!(text, "done\r\n");
    }

    /// Scenario: Stop a command
    #[test]
    fn stop() {
        let dir = tempfile::tempdir().unwrap();
        for force in [false, true] {
            let start = Instant::now();
            let line = "cmd /c ping -n 60 127.0.0.1 >nul& echo no>after";
            let running = Running::start(line, dir.path()).unwrap();
            std::thread::sleep(Duration::from_millis(1500));
            let id = running.group.id;
            let below = list_children(id);
            assert!(!below.is_empty());
            running.stop(force);
            let (_, status) = finish(&running);
            assert_eq!(problem(status).as_deref(), Some("was stopped"));
            assert!(start.elapsed() < Duration::from_secs(15));
            std::thread::sleep(Duration::from_millis(500));
            assert!(list_children(id).is_empty());
            assert!(below.iter().all(|id| list_children(*id).is_empty()));
            assert!(!dir.path().join("after").exists());
        }
    }

    /// Scenario: A program in the background
    #[test]
    fn background() {
        let start = Instant::now();
        let line = "start /b ping -n 60 127.0.0.1 >nul& echo started";
        let running = Running::start(line, Path::new(r"C:\")).unwrap();
        let (text, status) = finish(&running);
        assert!(text.contains("started") && status.success(), "{text} {status}");
        assert!(start.elapsed() < Duration::from_secs(20));
        running.stop(true);
        std::thread::sleep(Duration::from_millis(500));
        assert!(list_children(running.group.id).is_empty());
    }

    #[test]
    fn output_as_text() {
        let mut decoder = Decoder::new();
        let mut decode = |bytes: &[u8]| String::from_utf8(decoder.decode(bytes)).unwrap();
        assert_eq!(decode("aä\n".as_bytes()), "aä\n");
        // A letter that arrives in two parts.
        assert_eq!(decode(b"x\xc3"), "x");
        assert_eq!(decode(b"\xa4"), "ä");
        // 0x81 is a letter in every list of a console, and never the start of one in UTF-8.
        let text = decode("é\n\u{1}\n".as_bytes()) + &decode(b"b\x81\nend");
        assert!(text.starts_with("é\n") && text.ends_with("\nend") && !text.contains('\u{fffd}'));
        assert!(decoder.finish().is_empty());
    }

    #[test]
    fn problems() {
        use std::os::windows::process::ExitStatusExt;
        let problem = |code| problem(ExitStatus::from_raw(code));
        assert_eq!(problem(0), None);
        assert_eq!(problem(9009).unwrap(), "ended with error 9009");
        assert_eq!(problem(0xC000_0005).unwrap(), "ended with error 0xC0000005");
        assert_eq!(problem(STOPPED).unwrap(), "was stopped");
    }
}
