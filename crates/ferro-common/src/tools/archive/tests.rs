use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::Command;

use tempfile::TempDir;

use super::*;
use crate::options::Options;

/// `a.txt` with `hello`.
const ZIP: &[u8] = b"PK\x03\x04\x0a\0\0\0\0\0\x33\xb8\x21\x5e\x20\x30\x3a\x36\x06\0\0\0\x06\0\0\0\x05\0\0\0\
    a.txthello\nPK\x01\x02\x1e\x03\x0a\0\0\0\0\0\x33\xb8\x21\x5e\x20\x30\x3a\x36\x06\0\0\0\x06\0\0\0\x05\0\
    \0\0\0\0\0\0\x01\0\0\0\xa4\x81\0\0\0\0a.txtPK\x05\x06\0\0\0\0\x01\0\x01\0\x33\0\0\0\x29\0\0\0\0\0";
/// The same with a password.
const LOCKED: &[u8] = b"PK\x03\x04\x0a\0\x09\0\0\0\x33\xb8\x21\x5e\x20\x30\x3a\x36\x12\0\0\0\x06\0\0\0\x05\0\
    \0\0a.txt\xbe\x91\x6a\xba\x66\xea\x2d\x44\xb3\x36\xf6\x80\x1e\xfd\x36\x54\x20\x42PK\x07\x08\x20\x30\
    \x3a\x36\x12\0\0\0\x06\0\0\0PK\x01\x02\x1e\x03\x0a\0\x09\0\0\0\x33\xb8\x21\x5e\x20\x30\x3a\x36\x12\0\
    \0\0\x06\0\0\0\x05\0\0\0\0\0\0\0\x01\0\0\0\xa4\x81\0\0\0\0a.txtPK\x05\x06\0\0\0\0\x01\0\x01\0\x33\0\
    \0\0\x45\0\0\0\0\0";

struct Test {
    root: PathBuf,
    _dir: TempDir,
}

impl Test {
    /// A folder with `in/a.txt` and `in/sub/b.txt`.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        fs::create_dir_all(root.join("in/sub")).unwrap();
        fs::write(root.join("in/a.txt"), "hello").unwrap();
        fs::write(root.join("in/sub/b.txt"), "b").unwrap();
        Self { root, _dir: dir }
    }

    fn state(&self) -> PathBuf {
        self.root.join("state")
    }

    /// Packs the folder `in`.
    fn pack(&self, name: &str, word: &str) -> PathBuf {
        let path = self.root.join(name);
        let output = File::create(&path).unwrap();
        let mut tar = Command::new("tar");
        tar.arg(word).arg("-C").arg(self.root.join("in")).args(["-f", "-", "."]).stdout(output);
        assert!(tar.status().unwrap().success());
        path
    }

    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.root.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn open(&self, path: &Path) -> Next {
        match open(&Place::local(path), &self.state()) {
            Next::Work(work) => (work.run)(&Watch::default()),
            next => next,
        }
    }

    fn open_folder(&self, path: &Path) -> PathBuf {
        match self.open(path) {
            Next::Open(place) => place.path,
            next => panic!("{}", describe(&next)),
        }
    }

    fn unpack(&self, path: &Path, watch: &Watch, least: u64) -> Result<Next, String> {
        unpack(path, (0, None), &disposal::home(&self.state()), watch, least)
    }

    /// The folders of unpacked archives.
    fn folders(&self) -> usize {
        let items = fs::read_dir(disposal::home(&self.state())).unwrap().flatten();
        items.filter(|item| item.path().is_dir()).count()
    }
}

fn describe(next: &Next) -> String {
    match next {
        Next::Note(text) => text.clone(),
        Next::Ask(form) => form.title.clone(),
        Next::Open(place) => place.path.display().to_string(),
        Next::Nothing => "nothing".into(),
        _ => "something else".into(),
    }
}

/// Scenario: Open an archive
/// Scenario: Leave an archive
#[test]
fn open_and_leave() {
    let test = Test::new();
    for (name, word) in
        [("a.tar", "-c"), ("b.tar.gz", "-cz"), ("c.TGZ", "-cz"), ("d.tar.xz", "-cJ")]
    {
        let path = test.pack(name, word);
        let root = test.open_folder(&path);
        assert!(root.starts_with(test.state()) && root.ends_with(name));
        assert_eq!(fs::read_to_string(root.join("sub/b.txt")).unwrap(), "b");
        let place = Place::local(root.join("sub"));
        assert_eq!(crate::ask::path_text(&place), path.join("sub").display().to_string());
        // Home is written as `~`.
        assert_eq!(crate::ask::place_path(&place), format::folder(&path.join("sub")));
        assert_eq!(real_path(&path.join("sub")), root.join("sub"));
        assert!(is_inside(&place) && !is_inside(&Place::local(&path)));

        let top = Place::local(&root);
        assert!(item_of(&top) == Place::local(&path) && item_of(&place) == place);
        let cd = |text, here: &Place| resolve_folder(text, here, Path::new("/home/anna"));
        assert_eq!(cd("..", &top), test.root);
        assert_eq!(cd("..", &place), root);
        assert_eq!(cd("sub", &top), root.join("sub"));
        assert_eq!(cd("~", &top), Path::new("/home/anna"));
    }
    // A download can be unpacked already, and keep its name.
    let plain = test.pack("plain.tar.gz", "-c");
    assert!(test.open_folder(&plain).join("a.txt").exists());
    for name in ["a.docx", "b.jar", "zip", "c.odt", "d.gz"] {
        assert!(!is_archive(Path::new(name)), "{name}");
    }
}

/// An archive in an archive is shown in it.
#[test]
fn nested() {
    let test = Test::new();
    let inner = test.pack("inner.tar", "-c");
    fs::rename(&inner, test.root.join("in/inner.tar")).unwrap();
    let outer = test.pack("outer.tar", "-c");
    let first = test.open_folder(&outer);
    let second = test.open_folder(&first.join("inner.tar"));
    let shown = outer.join("inner.tar/sub");
    assert_eq!(shown_path(&second.join("sub")), shown);
    assert_eq!(real_path(&shown), second.join("sub"));
    assert_eq!(item_of(&Place::local(&second)).parent().unwrap().path, first);
    assert_eq!(folder_outside(second), test.root);
}

/// Scenario: Open an archive again
#[test]
fn again() {
    let test = Test::new();
    let path = test.pack("a.tar", "-c");
    let first = test.open_folder(&path);
    assert!(matches!(open(&Place::local(&path), &test.state()), Next::Open(_)));
    fs::write(test.root.join("in/new.txt"), vec![b'x'; 20_000]).unwrap();
    test.pack("a.tar", "-c");
    let second = test.open_folder(&path);
    assert!(first != second && second.join("new.txt").exists());
    assert_eq!(real_path(&path), second);
}

/// Scenario: Archive names with special signs
#[test]
fn names() {
    let test = Test::new();
    test.write("a1.zip", b"wrong one");
    let has_zip = system::choose_tool(Kind::Zip, &test.root.join("a1.zip")).is_ok();
    for stem in ["a[1]", "-rf", "host:x", "a b*", "ä\n'$HOME'", "--checkpoint-action=exec=x"] {
        let path = test.pack(&format!("{stem}.tar.gz"), "-cz");
        assert!(test.open_folder(&path).join("a.txt").exists(), "{stem}");
        if has_zip {
            let path = test.write(&format!("{stem}.zip"), ZIP);
            let text = fs::read_to_string(test.open_folder(&path).join("a.txt"));
            assert_eq!(text.unwrap(), "hello\n", "{stem}");
        }
    }
}

/// Scenario: Cancel the unpacking
#[test]
fn cancel() {
    let test = Test::new();
    let path = test.pack("a.tar", "-c");
    let watch = Watch::default();
    watch.stop();
    assert!(matches!(test.unpack(&path, &watch, 0), Ok(Next::Nothing)));
    assert_eq!(test.folders(), 0);
    close(&test.state());
    assert!(matches!(test.unpack(&path, &Watch::default(), 0), Ok(Next::Nothing)));
    assert_eq!(test.folders(), 0);
    // A program that would go on is ended by the one who waits for it.
    let mut sleep = Command::new("sleep").arg("60").spawn().unwrap();
    assert_eq!(follow(&mut sleep, &test.root, 0, &|| true), Ok(None));
    sleep.kill().unwrap();
    sleep.wait().unwrap();
}

/// Scenario: Remember the folder with the archive
#[test]
fn remembered() {
    let test = Test::new();
    let root = test.open_folder(&test.pack("a.tar", "-c"));
    let mut options = Options::default();
    options.remember_folders = true;
    let places = [Place::local(root.join("sub")), Place::local("/srv")];
    options.save_folders(places, &test.root.join("settings.toml"));
    assert_eq!(options.folders, [test.root.clone(), "/srv".into()]);
}

/// Scenario: Change something in an archive
/// Scenario: An archive as the target
#[test]
fn only_for_reading() {
    let test = Test::new();
    let inside = Place::local(test.open_folder(&test.pack("a.tar", "-c")).join("sub"));
    let outside = Place::local(&test.root);
    let changes = ["move", "rename", "new-folder", "edit", "permissions", "new-link", "trash"];
    for command in changes.into_iter().chain(["delete", "rename-many", "open-vscode"]) {
        assert!(refuses(command, &inside, &outside), "{command}");
        assert!(!refuses(command, &outside, &outside), "{command}");
    }
    for command in ["copy", "move", "new-link"] {
        assert!(refuses(command, &outside, &inside), "{command}");
    }
    for command in ["copy", "view", "find", "folder-size", "up", "invert"] {
        assert!(!refuses(command, &inside, &outside), "{command}");
    }
    assert!(!refuses("trash", &outside, &inside));
}

/// Scenario: A program is missing
#[test]
fn missing_program() {
    let missing = ("no-such-program-of-ferro", &["x"][..]);
    let tool = system::prepare_first(&[missing], "unzip", Path::new("/a.zip"));
    assert_eq!(tool.err().unwrap(), "Install unzip to open this archive.");
    assert!(system::prepare_first(&[missing, ("sh", &["-c"])], "", Path::new("/dev/null")).is_ok());
}

/// Scenario: A damaged archive
#[test]
fn damaged() {
    let test = Test::new();
    let text = describe(&test.open(&test.write("a.tar.gz", b"\x1f\x8bnothing")));
    assert_eq!(text, "a.tar.gz cannot be opened. It may be damaged.");
    assert_eq!(test.folders(), 0);

    fs::write(test.root.join("in/z"), vec![1; 50_000]).unwrap();
    let whole = fs::read(test.pack("whole.tar", "-c")).unwrap();
    let path = test.write("b.tar", &whole[..30_000]);
    for _ in 0..2 {
        // The question comes again as long as nobody has the whole archive.
        let Next::Ask(form) = test.open(&path) else { panic!("no question") };
        assert_eq!(form.title, "b.tar could not be read completely");
        let next = (form.buttons[0].call)(&super::super::Answers::default());
        assert!(matches!(next, Next::Open(place) if place.path.ends_with("b.tar")));
        assert_eq!(test.folders(), 1);
    }
}

/// Scenario: An archive with a password
#[test]
fn password() {
    let test = Test::new();
    let path = test.write("a.zip", LOCKED);
    if system::choose_tool(Kind::Zip, &path).is_ok() {
        let text = describe(&test.open(&path));
        assert_eq!(text, "a.zip has a password. Ferro cannot open such archives.");
        assert_eq!(test.folders(), 0);
    }
}

/// Scenario: The disk gets full while unpacking
#[test]
fn full_disk() {
    let test = Test::new();
    let path = test.pack("a.tar", "-c");
    let reason = test.unpack(&path, &Watch::default(), u64::MAX).err().unwrap();
    assert!(reason.contains("because less than") && reason.contains("are free"), "{reason}");
    assert_eq!(test.folders(), 0);
}

/// Scenario: Links and rights in an archive
#[test]
fn untrusted_content() {
    let test = Test::new();
    let root = test.open_folder(&test.pack("a.tar", "-c"));
    let outside = test.root.join("in");
    symlink(&outside, root.join("out")).unwrap();
    symlink("../../../../../in", root.join("up")).unwrap();
    symlink("sub", root.join("fine")).unwrap();
    symlink(outside.join("a.txt"), root.join("file")).unwrap();
    let set = |path: &Path, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    set(&outside, 0o555);
    set(&root.join("a.txt"), 0o4011);
    set(&root.join("sub"), 0o2000);
    assert!(Command::new("mkfifo").arg(root.join("pipe")).status().unwrap().success());
    tidy(&root, &|| false);

    assert_eq!((mode(&root.join("a.txt")), mode(&root.join("sub"))), (0o411, 0o700));
    assert_eq!(mode(&outside), 0o555);
    set(&outside, 0o755);
    assert!(!root.join("pipe").exists() && root.join("out").is_symlink());
    for name in ["out", "up", "out/sub", "file"] {
        assert!(leads_out(&root.join(name)), "{name}");
    }
    for name in ["fine", "fine/b.txt", "sub"] {
        assert!(!leads_out(&root.join(name)), "{name}");
    }
    let shown = crate::list::read_folder(&Place::local(root.join("out")), false);
    assert_eq!(shown.err().unwrap(), LEADS_OUT);
    let place = Place::local(&root);
    assert_eq!(crate::text::choose_file(&place, vec![root.join("file")]).unwrap_err(), LEADS_OUT);
    assert!(
        !check_file(&root.join("file")).unwrap().1 && check_file(&root.join("a.txt")).unwrap().1
    );
}

/// Scenario: Unpacked files are removed
#[test]
fn removed() {
    let test = Test::new();
    let root = test.open_folder(&test.pack("a.tar", "-c"));
    symlink(test.root.join("in"), root.join("out")).unwrap();
    fs::set_permissions(root.join("sub"), fs::Permissions::from_mode(0o000)).unwrap();
    assert_eq!(test.folders(), 1);
    close(&test.state());
    assert_eq!(test.folders(), 0);
    assert!(test.root.join("in/sub/b.txt").exists());
    assert_eq!(shown_path(&root), root);
}

/// Scenario: Unpacked files after a crash
#[test]
fn after_a_crash() {
    let test = Test::new();
    let root = test.open_folder(&test.pack("a.tar", "-c"));
    let home = disposal::home(&test.state());
    for name in ["crashed", "half"] {
        fs::create_dir_all(home.join(name).join("x/b.zip")).unwrap();
    }
    fs::write(home.join("crashed/lock"), "").unwrap();
    symlink(test.root.join("in"), home.join("crashed/x/out")).unwrap();
    symlink(test.root.join("in"), home.join("link")).unwrap();
    assert_eq!(fs::metadata(&home).unwrap().permissions().mode() & 0o777, 0o700);
    disposal::remove_unused(&home);
    assert!(root.join("a.txt").exists() && test.root.join("in/a.txt").exists());
    assert!(!home.join("crashed").exists() && !home.join("half").exists());
}
