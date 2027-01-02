//! What a folder holds in total.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::time::SystemTime;

use ferro_core::Kind;
use ferro_remote::Place;

use super::tree::{Walk, count};
use super::{Context, Entry, Next, Watch, Work};
use crate::format;

/// Counted folders of one place. Each is known as long as its folder has the same time.
#[derive(Default)]
pub struct Sizes(HashMap<OsString, (u64, Option<SystemTime>)>);

impl Sizes {
    pub fn add<'a>(
        &mut self,
        sizes: Vec<(OsString, u64)>,
        entries: impl Iterator<Item = &'a Entry>,
    ) {
        let times: HashMap<_, _> = entries.map(|entry| (&entry.name, entry.modified)).collect();
        for (name, size) in sizes {
            let time = times.get(&name).copied().flatten();
            self.0.insert(name, (size, time));
        }
    }

    pub fn show_in(&self, entries: &mut [Entry]) {
        for entry in entries.iter_mut().filter(|entry| entry.folder) {
            if let Some((size, time)) = self.0.get(&entry.name)
                && *time == entry.modified
            {
                (entry.size, entry.counted) = (*size, true);
            }
        }
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

pub fn start(context: &Context) -> Next {
    let here = &context.here;
    let selected: HashSet<_> = here.selected.iter().filter_map(|path| path.file_name()).collect();
    let folders = here.entries.iter().filter(|entry| {
        let is_chosen = selected.is_empty() || selected.contains(entry.name.as_os_str());
        is_chosen && entry.folder && entry.link.is_none()
    });
    let folders: Vec<_> = folders.map(|entry| entry.name.clone()).collect();
    if folders.is_empty() {
        return Next::Note(match selected.is_empty() {
            true => "There are no folders here.".into(),
            false => "Only folders can be counted. Select one or more.".into(),
        });
    }
    let place = here.place.clone();
    let work = Work::new("Folder size", move |watch| add_up(place, &folders, watch));
    Next::Work(work.until_stopped())
}

fn add_up(place: Place, folders: &[OsString], watch: &Watch) -> Next {
    let mut walk = Walk::new(&place, watch);
    let (mut sizes, mut total, mut files) = (Vec::new(), 0, 0);
    // The last counted folder with each file that has several names.
    let mut linked = HashMap::new();
    for (index, name) in folders.iter().enumerate() {
        if !walk.enter(place.path.join(name)) {
            continue;
        }
        let (mut size, before) = (0, walk.opened);
        while let Some((folder, items)) = walk.read_next() {
            for item in items {
                match item.kind() {
                    Kind::Folder => {
                        walk.enter(folder.join(item.name()));
                    }
                    Kind::File => {
                        files += 1;
                        let (bytes, link) = item.measure();
                        let last = link.and_then(|link| linked.insert(link, index));
                        if last != Some(index) {
                            size += bytes;
                        }
                        if last.is_none() {
                            total += bytes;
                        }
                    }
                    Kind::Link | Kind::Special => {}
                }
            }
            let name = name.to_string_lossy();
            watch.say(format!("{name}\n{}, {}", count(files, "file"), format::size(size)));
        }
        if walk.is_cut_short() {
            break;
        }
        // Without permission the size is not 0, but unknown.
        if walk.opened > before {
            sizes.push((name.clone(), size));
        }
    }
    let gaps = walk.describe_gaps();
    let note = match sizes.as_slice() {
        // The total has parts of a folder that was not finished.
        _ if walk.is_cut_short() => {
            format!("{} of {} counted.{gaps}", sizes.len(), count(folders.len(), "folder"))
        }
        [] if !gaps.is_empty() => gaps.trim_start().into(),
        [] => "This folder belongs to the system and is not on a disk.".into(),
        [(name, size)] => {
            format!("{} holds {}.{gaps}", name.to_string_lossy(), format::size(*size))
        }
        sizes => format!("{} hold {}.{gaps}", count(sizes.len(), "folder"), format::size(total)),
    };
    Next::Sizes { place, sizes, note }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;
    use crate::list::read_folder;
    use crate::options::Options;
    use crate::tools::View;

    fn context(folder: &Path, selected: &[&str]) -> Context {
        let place = Place::local(folder);
        let entries = read_folder(&place, false).unwrap().entries;
        let selected = selected.iter().map(|name| folder.join(name)).collect();
        let here = View { place, entries, selected, marked: true, filter: String::new() };
        let options = Options::default();
        Context { other: here.clone(), here, options, state: folder.into() }
    }

    /// The sizes in the order of the names, and the note.
    fn run(context: &Context, watch: &Watch) -> (Vec<(String, u64)>, String) {
        match start(context) {
            Next::Work(work) => match (work.run)(watch) {
                Next::Sizes { sizes, note, .. } => {
                    let text = |(name, size): (OsString, _)| (name.into_string().unwrap(), size);
                    let mut sizes: Vec<_> = sizes.into_iter().map(text).collect();
                    sizes.sort();
                    (sizes, note)
                }
                _ => panic!("no sizes"),
            },
            Next::Note(note) => (Vec::new(), note),
            _ => panic!("no work"),
        }
    }

    fn make() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, size) in [("a/1", 10), ("a/b/.2", 20), ("c/3", 3), ("file", 9)] {
            let path = dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, vec![b'x'; size]).unwrap();
        }
        dir
    }

    /// Scenario: A changed folder
    #[test]
    fn forgets_changed() {
        let dir = make();
        let read = || read_folder(&Place::local(dir.path()), false).unwrap().entries;
        let (mut entries, mut sizes) = (read(), Sizes::default());
        sizes.add(vec![("a".into(), 30), ("c".into(), 3)], entries.iter());
        entries
            .iter_mut()
            .filter(|entry| entry.name == "c")
            .for_each(|entry| entry.modified = None);
        sizes.show_in(&mut entries);
        let counted = entries.iter().filter(|entry| entry.counted).map(|entry| entry.size);
        assert_eq!(counted.collect::<Vec<_>>(), [30]);
    }

    /// Scenario: Size of selected folders
    /// Scenario: Size of all folders
    /// Scenario: Nothing to count
    #[test]
    fn sizes() {
        let dir = make();
        let run =
            |folder: &Path, selected: &[&str]| run(&context(folder, selected), &Watch::default());
        assert_eq!(
            run(dir.path(), &["a", "file"]),
            ([("a".into(), 30)].into(), "a holds 30 B.".into())
        );
        let (all, note) = run(dir.path(), &[]);
        assert_eq!(all, [("a".into(), 30), ("c".into(), 3)]);
        assert_eq!(note, "2 folders hold 33 B.");
        assert!(run(dir.path(), &["file"]).1.starts_with("Only folders"));
        assert_eq!(run(&dir.path().join("c"), &[]).1, "There are no folders here.");
    }

    /// Scenario: Links in a counted folder
    /// Scenario: One file with several names
    #[cfg(unix)]
    #[test]
    fn links() {
        let dir = make();
        let at = |name: &str| dir.path().join(name);
        std::os::unix::fs::symlink(dir.path(), at("a/all")).unwrap();
        std::os::unix::fs::symlink(at("file"), at("a/file")).unwrap();
        std::os::unix::fs::symlink(at("a"), at("link")).unwrap();
        for name in ["a/again", "a/b/again", "c/again"] {
            fs::hard_link(at("a/1"), at(name)).unwrap();
        }
        let (sizes, note) = run(&context(dir.path(), &[]), &Watch::default());
        assert_eq!(sizes, [("a".into(), 30), ("c".into(), 13)]);
        assert_eq!(note, "2 folders hold 33 B.");
        assert!(
            run(&context(dir.path(), &["link"]), &Watch::default()).1.starts_with("Only folders")
        );
    }

    /// Scenario: Stop counting
    #[test]
    fn stopped() {
        let dir = make();
        let watch = Watch::default();
        watch.stop();
        let (sizes, note) = run(&context(dir.path(), &[]), &watch);
        assert!(sizes.is_empty());
        assert_eq!(note, "0 of 2 folders counted. Stopped early.");
    }

    /// Scenario: Folders that cannot be counted
    #[test]
    fn closed_folders() {
        let dir = make();
        let context = context(dir.path(), &[]);
        fs::remove_dir_all(dir.path().join("a")).unwrap();
        let (sizes, note) = run(&context, &Watch::default());
        assert_eq!(sizes, [("c".into(), 3)]);
        assert_eq!(note, "c holds 3 B. 1 folder could not be opened.");
    }
}
