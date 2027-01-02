//! One folder panel.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, SystemTime};

use ferro_common::list::{Entry, Shown, read_folder};
use ferro_common::options::Options;
use ferro_common::pattern::Pattern;
use ferro_common::tools::folder_size::Sizes;
use ferro_common::tools::jump::{Jump, Step};
use ferro_common::tools::{View, archive};
use ferro_common::trail::Trail;
use ferro_common::{format, home};
use ferro_remote::{Connection, Place};

use crate::sys::HAS_DISKS_ABOVE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Name,
    Size,
    Modified,
}

/// Where the cursor goes after reading.
enum Then {
    Top,
    Name(OsString),
    Keep,
}

pub struct Panel {
    pub place: Place,
    /// They always belong to `place`. While another folder is read, there are none.
    pub entries: Vec<Entry>,
    pub free: Option<u64>,
    /// Shown instead of the entries.
    pub message: String,
    /// The row with the cursor. Row 0 leads to the folder above, if there is one.
    pub cursor: usize,
    /// The first visible row, and the number of rows that fit.
    pub top: usize,
    pub height: usize,
    pub picked: HashSet<OsString>,
    pub sort: Sort,
    pub reverse: bool,
    folders_first: bool,
    hidden: bool,
    /// Only files that fit are shown. Empty without a filter.
    filter: String,
    /// The letters that look for a name.
    pub jump: Option<Jump>,
    /// Counted folders of this place.
    sizes: Sizes,
    trail: Trail,
    reading: Option<(Receiver<Shown>, Then)>,
    /// When the folder itself was changed last, to notice changes of other programs.
    changed: Option<SystemTime>,
}

impl Panel {
    pub fn new(path: PathBuf, options: &Options) -> Self {
        let mut panel = Self {
            place: Place::local(path),
            entries: Vec::new(),
            free: None,
            message: String::new(),
            cursor: 0,
            top: 0,
            height: 1,
            picked: HashSet::new(),
            sort: Sort::Name,
            reverse: false,
            folders_first: options.folders_first,
            hidden: options.hidden_files,
            filter: String::new(),
            jump: None,
            sizes: Sizes::default(),
            trail: Trail::default(),
            reading: None,
            changed: None,
        };
        panel.start_reading(Then::Top);
        panel
    }

    pub fn use_options(&mut self, options: &Options) {
        let other = (options.folders_first, options.hidden_files);
        if other != (self.folders_first, self.hidden) {
            (self.folders_first, self.hidden) = other;
            self.start_reading(Then::Keep);
        }
    }

    // ----- Rows -----

    pub fn has_up(&self) -> bool {
        self.place.path.parent().is_some() || (HAS_DISKS_ABOVE && self.place.is_local())
    }

    pub fn rows(&self) -> usize {
        self.entries.len() + usize::from(self.has_up())
    }

    /// The entry in a row, or nothing for the folder above.
    pub fn entry(&self, row: usize) -> Option<&Entry> {
        self.entries.get(row.checked_sub(usize::from(self.has_up()))?)
    }

    pub fn is_picked(&self, entry: &Entry) -> bool {
        self.picked.contains(&entry.name)
    }

    /// The selected items, or the one with the cursor.
    pub fn selected(&self) -> Vec<PathBuf> {
        let path = |entry: &Entry| self.place.path.join(&entry.name);
        if self.picked.is_empty() {
            return self.entry(self.cursor).map(path).into_iter().collect();
        }
        self.entries.iter().filter(|entry| self.is_picked(entry)).map(path).collect()
    }

    pub fn toggle_pick(&mut self, step: isize) {
        if let Some(name) = self.entry(self.cursor).map(|entry| entry.name.clone())
            && !self.picked.remove(&name)
        {
            self.picked.insert(name);
        }
        let last = self.rows().saturating_sub(1);
        self.cursor = self.cursor.saturating_add_signed(step).min(last);
    }

    pub fn pick_all(&mut self) {
        let all = self.entries.iter().map(|entry| entry.name.clone());
        self.picked =
            if self.picked.len() == self.entries.len() { HashSet::new() } else { all.collect() };
    }

    /// The panel as a function of both apps sees it.
    pub fn view(&self) -> View {
        View {
            place: self.place.clone(),
            entries: self.entries.clone(),
            selected: self.selected(),
            marked: !self.picked.is_empty(),
            filter: self.filter.clone(),
        }
    }

    /// Marks exactly these names.
    pub fn mark(&mut self, names: HashSet<OsString>) {
        let there: HashSet<_> = self.entries.iter().map(|entry| &entry.name).collect();
        let is_old = names.iter().any(|name| !there.contains(name));
        self.picked = names;
        if is_old {
            // A server does not tell about new files. Reading forgets what is really missing.
            self.refresh();
        }
    }

    fn forget_missing_picks(&mut self) {
        let there: HashSet<_> = self.entries.iter().map(|entry| &entry.name).collect();
        self.picked.retain(|name| there.contains(name));
    }

    /// Reads again and marks items that just got these names, if they are here. Marks that the
    /// person set meanwhile stay as they are.
    pub fn show_renamed(&mut self, folder: &Place, names: HashSet<OsString>) {
        if *folder == self.place && self.picked.is_empty() {
            self.picked = names;
        }
        self.refresh();
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Shows only files that fit the pattern, as long as this folder is open.
    pub fn use_filter(&mut self, filter: String) {
        let under = self.entry(self.cursor).map(|entry| entry.name.clone());
        self.filter = filter;
        // A quick key must not reach a file that the filter hides.
        self.hide_files();
        self.move_cursor_to(under);
        self.start_reading(Then::Keep);
    }

    fn hide_files(&mut self) {
        let filter = Pattern::new(&self.filter);
        self.entries.retain(|entry| entry.fits(&filter));
        self.forget_missing_picks();
    }

    /// Moves the cursor to the name that the letters of the jump find.
    pub fn follow_jump(&mut self, step: Step) {
        let up = usize::from(self.has_up());
        let names: Vec<&str> = self.entries.iter().map(|entry| entry.shown.as_str()).collect();
        if let Some(jump) = &mut self.jump
            && let Some(index) = jump.follow(step, &names, self.cursor.checked_sub(up))
        {
            self.cursor = index + up;
        }
    }

    pub fn use_sizes(&mut self, sizes: Vec<(OsString, u64)>) {
        self.sizes.add(sizes, self.entries.iter());
        self.show_sizes();
        self.sort_by(self.sort, self.reverse);
    }

    fn show_sizes(&mut self) {
        self.sizes.show_in(&mut self.entries);
    }

    /// `3 of 12 items selected, 4 MB`, like in the desktop app.
    pub fn describe_count(&self) -> String {
        let all = format::items(self.entries.len());
        if self.picked.is_empty() {
            return all;
        }
        let picked = self.entries.iter().filter(|entry| self.is_picked(entry) && entry.has_size());
        let bytes: u64 = picked.map(|entry| entry.size).sum();
        let size = if bytes > 0 { format!(", {}", format::size(bytes)) } else { String::new() };
        format!("{} of {all} selected{size}", self.picked.len())
    }

    // ----- Moving around -----

    pub fn home(&self) -> PathBuf {
        match &self.place.server {
            Some(server) => server.home().to_path_buf(),
            None => home(),
        }
    }

    /// Opens a folder on the same computer.
    pub fn open_path(&mut self, path: PathBuf) {
        self.open_place(self.place.with_path(path));
    }

    pub fn open_place(&mut self, place: Place) {
        if place != self.place {
            self.trail.leave(self.place.clone());
            self.show_place(place, Then::Top);
        }
    }

    pub fn go_up(&mut self) {
        let item = archive::item_of(&self.place);
        if let (Some(parent), Some(name)) = (item.parent(), item.path.file_name()) {
            let name = name.to_os_string();
            self.trail.leave(self.place.clone());
            self.show_place(parent, Then::Name(name));
        }
    }

    /// Opens the folder of an item, with the cursor on it.
    pub fn open_item(&mut self, item: &Place) {
        let (Some(folder), Some(name)) = (item.parent(), item.path.file_name()) else { return };
        if folder != self.place {
            self.trail.leave(self.place.clone());
        }
        // A filter could hide it.
        self.filter.clear();
        self.show_place(folder, Then::Name(name.to_os_string()));
    }

    pub fn go_back(&mut self) {
        if let Some(place) = self.trail.go_back(self.place.clone()) {
            self.show_place(place, Then::Top);
        }
    }

    pub fn go_forward(&mut self) {
        if let Some(place) = self.trail.go_forward(self.place.clone()) {
            self.show_place(place, Then::Top);
        }
    }

    /// Forgets a closed connection. With `new`, the panel shows the same folder there.
    pub fn forget_connection(&mut self, old: &Arc<Connection>, new: Option<&Arc<Connection>>) {
        self.trail.forget_connection(old);
        if self.place.uses(old) {
            let place = match new {
                Some(new) => Place::on(new, self.place.path.clone()),
                None => Place::local(home()),
            };
            self.show_place(place, Then::Top);
        }
    }

    fn show_place(&mut self, place: Place, then: Then) {
        if place != self.place {
            self.filter.clear();
            self.sizes.clear();
        }
        self.place = place;
        self.jump = None;
        // The old entries belong to another folder. A key must never reach them.
        self.entries.clear();
        self.picked.clear();
        self.free = None;
        self.cursor = 0;
        self.top = 0;
        self.start_reading(then);
    }

    // ----- Reading -----

    pub fn refresh(&mut self) {
        // A folder that is just being opened keeps the place for its cursor.
        let then = match self.reading.take() {
            Some((_, then)) => then,
            None => Then::Keep,
        };
        self.start_reading(then);
    }

    /// Reads the folder again and puts the cursor on this item, if it is here.
    pub fn show_item(&mut self, item: &Place) {
        if item.parent().as_ref() == Some(&self.place)
            && let Some(name) = item.path.file_name()
        {
            self.start_reading(Then::Name(name.to_os_string()));
        }
    }

    fn start_reading(&mut self, then: Then) {
        let (send, news) = channel();
        let (place, hidden) = (self.place.clone(), self.hidden);
        std::thread::spawn(move || {
            // Nobody listens any more if another folder was opened meanwhile.
            let _ = send.send(read_folder(&place, hidden));
        });
        self.reading = Some((news, then));
        // Most folders are read at once. Then keys that were pressed quickly find their rows.
        self.take_content(Duration::from_millis(120));
        if self.reading.is_some() && self.entries.is_empty() {
            self.message = "Reading the folder…".into();
        }
    }

    pub fn is_reading(&self) -> bool {
        self.reading.is_some()
    }

    /// Takes the content of the folder when it has arrived.
    pub fn take_content(&mut self, time: Duration) {
        use std::sync::mpsc::RecvTimeoutError::Timeout;
        let Some((news, _)) = &self.reading else { return };
        let shown = match news.recv_timeout(time) {
            Err(Timeout) => return,
            Ok(shown) => shown,
            Err(_) => Err("This folder cannot be opened.".into()),
        };
        if let Some((_, then)) = self.reading.take() {
            self.show_content(shown, then);
        }
    }

    /// Reads a local folder again if another program changed it.
    pub fn refresh_if_changed(&mut self) {
        if self.reading.is_none() && self.read_change_time() != self.changed {
            self.refresh();
        }
    }

    fn read_change_time(&self) -> Option<SystemTime> {
        match self.place.server {
            Some(_) => None,
            None => std::fs::metadata(&self.place.path).and_then(|meta| meta.modified()).ok(),
        }
    }

    fn show_content(&mut self, shown: Shown, then: Then) {
        self.changed = self.read_change_time();
        let under = self.entry(self.cursor).map(|entry| entry.name.clone());
        self.message.clear();
        match shown {
            Ok(content) => {
                (self.entries, self.free) = (content.entries, content.free);
                self.show_sizes();
            }
            Err(text) => {
                self.entries.clear();
                self.free = None;
                self.message = text;
            }
        }
        self.hide_files();
        self.sort_entries();
        let name = match then {
            Then::Top => return self.cursor = 0,
            Then::Name(name) => Some(name),
            Then::Keep => under,
        };
        self.move_cursor_to(name);
    }

    /// Puts the cursor on a name. If it is gone, the next one takes its place.
    fn move_cursor_to(&mut self, name: Option<OsString>) {
        let found = name.and_then(|name| self.entries.iter().position(|entry| entry.name == name));
        let row = found.map(|index| index + usize::from(self.has_up()));
        self.cursor = row.unwrap_or(self.cursor).min(self.rows().saturating_sub(1));
    }

    pub fn sort_by(&mut self, sort: Sort, reverse: bool) {
        let under = self.entry(self.cursor).map(|entry| entry.name.clone());
        (self.sort, self.reverse) = (sort, reverse);
        self.sort_entries();
        self.move_cursor_to(under);
    }

    fn sort_entries(&mut self) {
        let (sort, reverse, folders_first) = (self.sort, self.reverse, self.folders_first);
        self.entries.sort_by(|a, b| {
            let folders = if folders_first { b.folder.cmp(&a.folder) } else { Ordering::Equal };
            let names = format::compare_names(&a.shown, &b.shown);
            let order = match sort {
                Sort::Name => names,
                Sort::Size => a.size.cmp(&b.size).then(names),
                Sort::Modified => a.modified.cmp(&b.modified).then(names),
            };
            folders.then(if reverse { order.reverse() } else { order })
        });
    }
}
