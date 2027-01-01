//! What differs between Linux and Windows in the window.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

/// Name, icon and folder of a disk.
pub type Disk = (String, &'static str, PathBuf);

#[cfg(unix)]
pub use unix::*;
#[cfg(windows)]
pub use windows::*;

#[cfg(unix)]
mod unix {
    use std::io::Write;

    use gtk::gio;
    use gtk::prelude::*;

    use super::*;

    /// The root of all files, and every disk that is mounted.
    pub fn list_disks() -> Vec<Disk> {
        let mut disks = vec![("File system".into(), "drive-harddisk-symbolic", PathBuf::from("/"))];
        for mount in gio::VolumeMonitor::get().mounts() {
            if let Some(path) = mount.root().path() {
                disks.push((mount.name().into(), "drive-removable-media-symbolic", path));
            }
        }
        disks
    }

    /// The name of a folder that has no folder above it.
    pub fn name_root(_: &Path) -> String {
        "File system".into()
    }

    /// The root of all files is known by its sign.
    pub fn shorten_disk<'a>(name: &'a str, _: &Path) -> Cow<'a, str> {
        if name == "File system" { "/".into() } else { name.into() }
    }

    /// One-colour icons for a file, the best one first.
    pub fn choose_icons(name: &str) -> Vec<String> {
        let (kind, _) = gio::content_type_guess(Some(name), None::<&[u8]>);
        let icon = gio::content_type_get_symbolic_icon(&kind);
        let names =
            icon.downcast_ref::<gio::ThemedIcon>().map(|icon| icon.names()).unwrap_or_default();
        names.iter().filter(|name| name.ends_with("-symbolic")).map(ToString::to_string).collect()
    }

    /// Starts the program that the desktop uses for texts, and returns its name.
    pub fn start_editor(path: &Path, window: &impl IsA<gtk::Widget>) -> Result<String, String> {
        let editor = gio::AppInfo::default_for_type("text/plain", false);
        let editor = editor.ok_or("No text editor was found. Install one to edit files.")?;
        let context = window.display().app_launch_context();
        let started = editor.launch(&[gio::File::for_path(path)], Some(&context));
        started.map_err(|e| format!("The editor did not start: {e}"))?;
        Ok(editor.name().into())
    }

    pub fn print(text: &str) {
        // The program that reads the text can close early, such as `head`.
        let _ = writeln!(std::io::stdout(), "{text}");
    }

    /// Sends bytes to a file or another program.
    pub fn write(bytes: &[u8]) {
        let _ = std::io::stdout().write_all(bytes);
    }

    pub fn print_error(text: &str) {
        eprintln!("{text}");
    }
}

#[cfg(windows)]
mod windows {
    use std::io::Write;
    use std::os::windows::io::AsRawHandle;

    use gtk::prelude::IsA;
    use winsafe::{AttachConsole, GetDriveType, PidParent, co};

    use super::*;

    /// Every drive with a letter.
    pub fn list_disks() -> Vec<Disk> {
        let disks = ferro_common::disks::list_disks().into_iter();
        let add_icon = |(name, path): (String, PathBuf)| {
            let icon = match GetDriveType(path.to_str()) {
                co::DRIVE::REMOVABLE => "drive-removable-media-symbolic",
                co::DRIVE::CDROM => "drive-optical-symbolic",
                co::DRIVE::REMOTE => "network-server-symbolic",
                _ => "drive-harddisk-symbolic",
            };
            (name, icon, path)
        };
        disks.map(add_icon).collect()
    }

    /// `C:` or `\\server\share`.
    pub fn name_root(path: &Path) -> String {
        path.display().to_string().trim_end_matches('\\').to_string()
    }

    /// `C:` is enough for a small button.
    pub fn shorten_disk<'a>(_: &'a str, path: &Path) -> Cow<'a, str> {
        name_root(path).into()
    }

    /// Windows has no themed icons for kinds of files, so they come from the end of the name.
    pub fn choose_icons(name: &str) -> Vec<String> {
        let end = Path::new(name).extension().unwrap_or_default().to_ascii_lowercase();
        let icon = match end.to_str().unwrap_or_default() {
            "avif" | "bmp" | "gif" | "heic" | "ico" | "jpeg" | "jpg" | "png" | "svg" | "tif"
            | "tiff" | "webp" => "image-x-generic-symbolic",
            "aac" | "flac" | "m4a" | "mp3" | "ogg" | "opus" | "wav" | "wma" => {
                "audio-x-generic-symbolic"
            }
            "avi" | "m4v" | "mkv" | "mov" | "mp4" | "mpeg" | "mpg" | "webm" | "wmv" => {
                "video-x-generic-symbolic"
            }
            "7z" | "bz2" | "cab" | "gz" | "iso" | "jar" | "msi" | "rar" | "tar" | "tgz" | "xz"
            | "zip" | "zst" => "package-x-generic-symbolic",
            "bat" | "cmd" | "com" | "exe" | "ps1" => "application-x-executable-symbolic",
            _ => return Vec::new(),
        };
        vec![icon.into()]
    }

    /// Starts Notepad, which every Windows has. The program that Windows opens a file with can be one
    /// that runs the file, for example a script.
    pub fn start_editor(path: &Path, _: &impl IsA<gtk::Widget>) -> Result<String, String> {
        let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let editor = PathBuf::from(windows).join("System32").join("notepad.exe");
        let started = std::process::Command::new(editor).arg(path).spawn();
        started.map_err(|e| format!("The editor did not start: {e}"))?;
        Ok("Notepad".into())
    }

    /// Prints to the terminal that started Ferro. A program with windows has no output there, unless
    /// it goes to a file or another program.
    pub fn print(text: &str) {
        if std::io::stdout().as_raw_handle().is_null() && AttachConsole(PidParent::Parent).is_ok() {
            if let Ok(mut terminal) = std::fs::OpenOptions::new().write(true).open("CONOUT$") {
                // The terminal shows its prompt already, because it does not wait for Ferro.
                let _ = writeln!(terminal, "\r\n{text}");
            }
        } else {
            let _ = writeln!(std::io::stdout(), "{text}");
        }
    }

    /// Windows gives such a program one way to the terminal, so errors go there too.
    /// Sends bytes to a file or another program.
    pub fn write(bytes: &[u8]) {
        let _ = std::io::stdout().write_all(bytes);
    }

    pub fn print_error(text: &str) {
        print(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons() {
        assert_eq!(
            choose_icons("holiday.PNG").last().map(String::as_str),
            Some("image-x-generic-symbolic")
        );
        assert!(choose_icons("a").iter().all(|name| name.ends_with("-symbolic")));
    }

    #[test]
    fn disks() {
        let root = if cfg!(windows) { ("C:", "C:\\") } else { ("File system", "/") };
        // A drive of Windows can have a label too, such as `Windows (C:)`.
        let disks = list_disks();
        let found = disks.iter().find(|(.., path)| path == Path::new(root.1));
        assert!(found.is_some_and(|(name, ..)| name.contains(root.0)));
        assert_eq!(name_root(Path::new(root.1)), root.0);
    }
}
