//! One folder panel.

mod locations;
mod table;

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ferro_bridge::media;
use ferro_common::pattern::Pattern;
use ferro_common::tools::favourites::{self, Favourite};
use ferro_common::tools::folder_size::Sizes;
use ferro_common::tools::jump::{Jump, Step};
use ferro_common::tools::{View, archive};
use ferro_remote::{Connection, Place};
use gtk::prelude::*;
use gtk::{gdk, gio, glib, pango};

use crate::list::{Shown, read_folder};
use crate::options::Options;
use crate::trail::Trail;
use crate::{ask, format, slow};
use table::{Table, entry_of, leads_up, up_entry};

/// What to select after a folder was read.
enum Then {
    /// The first row.
    Top,
    /// One name, after going up.
    Name(OsString),
    /// Items that just got these names.
    Names(HashSet<OsString>),
    /// What was selected before.
    Keep,
}

type Note = Box<dyn Fn(&str)>;
type OpenFavourite = Box<dyn Fn(&Favourite)>;

pub struct Panel {
    pub root: gtk::Box,
    place: RefCell<Place>,
    hidden: Cell<bool>,
    /// Only files that fit are shown. Empty without a filter.
    filter: RefCell<String>,
    /// The letters that look for a name.
    jump: RefCell<Option<Jump>>,
    /// Counted folders of this place.
    sizes: RefCell<Sizes>,
    /// The rows still belong to the folder before, so no key may work with them.
    is_old: Cell<bool>,
    /// What to select when the folder is read.
    next: RefCell<Option<Then>>,
    folders_first: Rc<Cell<bool>>,
    folder_order: gtk::CustomSorter,
    time: gtk::ColumnViewColumn,
    insert_moves: Cell<bool>,
    /// The person marked items with Space or Insert, so moving keeps them.
    marking: Cell<bool>,
    store: gio::ListStore,
    selection: gtk::MultiSelection,
    view: gtk::ColumnView,
    places: gtk::MenuButton,
    /// A button for each disk and server, like in the classic file managers.
    drives: gtk::Box,
    servers: RefCell<Vec<Arc<Connection>>>,
    /// Only for the list of places.
    favourites: RefCell<Vec<Favourite>>,
    crumbs: gtk::Box,
    address: gtk::Entry,
    bar: gtk::Stack,
    content: gtk::Stack,
    message: gtk::Label,
    /// Holds the message, and the focus while there are no rows. A label cannot have it.
    blank: gtk::Box,
    /// The name of the selected item, or how many there are.
    detail: gtk::Label,
    count: gtk::Label,
    free: gtk::Label,
    trail: RefCell<Trail>,
    monitor: RefCell<Option<gio::FileMonitor>>,
    reload: RefCell<Option<glib::SourceId>>,
    /// Counts reads, so that a slow old one cannot replace a newer one.
    turn: Cell<u32>,
    /// The rows had the focus before they were cleared for a slow folder.
    had_focus: Cell<bool>,
    on_focus: RefCell<Option<Box<dyn Fn()>>>,
    on_note: RefCell<Option<Note>>,
    on_place: RefCell<Option<Box<dyn Fn()>>>,
    on_favourite: RefCell<Option<OpenFavourite>>,
}

impl Panel {
    pub fn new(path: PathBuf, options: &Options) -> Rc<Self> {
        let Table { store, selection, view, time, folder_order, folders_first } =
            Table::new(options);
        let crumbs = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let scroll = gtk::ScrolledWindow::builder()
            .child(&crumbs)
            .hscrollbar_policy(gtk::PolicyType::External)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .hexpand(true)
            .build();
        let address = gtk::Entry::builder().hexpand(true).build();
        let bar = gtk::Stack::new();
        bar.set_hhomogeneous(false);
        bar.add_named(&scroll, Some("crumbs"));
        bar.add_named(&address, Some("address"));

        let places = gtk::MenuButton::builder()
            .icon_name("pan-down-symbolic")
            .tooltip_text("Places")
            .build();
        let drives = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        let drives_scroll = gtk::ScrolledWindow::builder()
            .child(&drives)
            .hscrollbar_policy(gtk::PolicyType::External)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .hexpand(true)
            .build();
        let free = gtk::Label::new(None);
        let drive_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        drive_row.add_css_class("drives");
        drive_row.append(&places);
        drive_row.append(&drives_scroll);
        drive_row.append(&free);
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        head.add_css_class("head");
        head.append(&bar);

        let message = gtk::Label::builder().wrap(true).css_classes(["message"]).build();
        let content = gtk::Stack::new();
        let list = gtk::ScrolledWindow::builder().child(&view).build();
        content.add_named(&list, Some("list"));
        let blank = gtk::Box::builder().focusable(true).build();
        message.set_hexpand(true);
        blank.append(&message);
        content.add_named(&blank, Some("message"));

        let detail = gtk::Label::builder().xalign(0.0).hexpand(true);
        let detail = detail.ellipsize(pango::EllipsizeMode::Middle).build();
        let count = gtk::Label::new(None);
        let foot = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        foot.add_css_class("foot");
        foot.append(&detail);
        foot.append(&count);

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.add_css_class("panel");
        root.append(&drive_row);
        root.append(&head);
        root.append(&content);
        root.append(&foot);

        let panel = Rc::new(Self {
            root,
            place: RefCell::new(Place::local(path)),
            hidden: Cell::new(options.hidden_files),
            filter: RefCell::default(),
            jump: RefCell::default(),
            sizes: RefCell::default(),
            is_old: Cell::new(false),
            next: RefCell::default(),
            folders_first,
            folder_order,
            time,
            insert_moves: Cell::new(options.insert_moves_down),
            marking: Cell::default(),
            store,
            selection,
            view,
            places: places.clone(),
            drives,
            servers: RefCell::default(),
            favourites: RefCell::default(),
            crumbs,
            address,
            bar,
            content,
            message,
            blank,
            detail,
            count,
            free,
            trail: RefCell::default(),
            monitor: RefCell::default(),
            reload: RefCell::default(),
            turn: Cell::new(0),
            had_focus: Cell::new(false),
            on_focus: RefCell::default(),
            on_note: RefCell::default(),
            on_place: RefCell::default(),
            on_favourite: RefCell::default(),
        });
        panel.connect_signals(&places);
        panel.start_reading(Then::Top);
        panel
    }

    fn connect_signals(self: &Rc<Self>, places: &gtk::MenuButton) {
        let weak = Rc::downgrade(self);
        self.view.connect_activate(move |_, position| {
            if let Some(panel) = weak.upgrade() {
                panel.open_row(position);
            }
        });
        let weak = Rc::downgrade(self);
        self.selection.connect_selection_changed(move |_, _, _| {
            if let Some(panel) = weak.upgrade() {
                panel.show_count();
            }
        });
        let focus = gtk::EventControllerFocus::new();
        let weak = Rc::downgrade(self);
        focus.connect_enter(move |_| {
            if let Some(panel) = weak.upgrade()
                && let Some(call) = &*panel.on_focus.borrow()
            {
                call();
            }
        });
        let weak = Rc::downgrade(self);
        focus.connect_leave(move |_| {
            let weak = weak.clone();
            // The rows lose the focus for a moment while they change.
            glib::idle_add_local_once(move || {
                if let Some(panel) = weak.upgrade().filter(|panel| !panel.has_row_focus()) {
                    panel.end_jump();
                }
            });
        });
        self.root.add_controller(focus);
        // A click on empty space makes the panel active too.
        let click = gtk::GestureClick::new();
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        click.connect_pressed(move |_, _, _, _| {
            if let Some(panel) = weak.upgrade() {
                panel.marking.set(false);
                panel.end_jump();
            }
            if let Some(panel) = weak.upgrade()
                && let Some(call) = &*panel.on_focus.borrow()
            {
                call();
            }
        });
        self.root.add_controller(click);

        let weak = Rc::downgrade(self);
        self.address.connect_activate(move |address| {
            if let Some(panel) = weak.upgrade() {
                let text = address.text();
                let home = panel.home();
                panel.open_path(archive::resolve_folder(&text, &panel.place(), &home));
                panel.focus();
            }
        });
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| match weak.upgrade() {
            Some(panel) if key == gdk::Key::Escape => {
                panel.bar.set_visible_child_name("crumbs");
                panel.focus();
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        });
        self.address.add_controller(keys);

        let weak = Rc::downgrade(self);
        places.set_create_popup_func(move |button| {
            if let Some(panel) = weak.upgrade() {
                button.set_popover(Some(&panel.build_places_popover()));
            }
        });
    }

    pub fn path(&self) -> PathBuf {
        self.place.borrow().path.clone()
    }

    /// The path for people. In an archive it is the one of the archive.
    fn shown_path(&self) -> PathBuf {
        let place = self.place.borrow();
        if place.is_local() { archive::shown_path(&place.path) } else { place.path.clone() }
    }

    /// The folder and the computer it is on.
    pub fn place(&self) -> Place {
        self.place.borrow().clone()
    }

    /// The home folder on the computer that is shown.
    pub fn home(&self) -> PathBuf {
        match &self.place.borrow().server {
            Some(server) => server.home().to_path_buf(),
            None => ferro_common::home(),
        }
    }

    /// Runs when the panel has something to say.
    pub fn connect_note(&self, call: impl Fn(&str) + 'static) {
        *self.on_note.borrow_mut() = Some(Box::new(call));
    }

    /// Opens a favourite. Its server may not be connected yet.
    pub fn connect_favourite(&self, call: impl Fn(&Favourite) + 'static) {
        *self.on_favourite.borrow_mut() = Some(Box::new(call));
    }

    /// Runs when the panel shows another folder.
    pub fn connect_place(&self, call: impl Fn() + 'static) {
        *self.on_place.borrow_mut() = Some(Box::new(call));
    }

    pub fn connect_focus(&self, call: impl Fn() + 'static) {
        *self.on_focus.borrow_mut() = Some(Box::new(call));
    }

    pub fn set_active(&self, active: bool) {
        if active {
            self.root.add_css_class("active");
        } else {
            self.root.remove_css_class("active");
        }
    }

    pub fn focus(&self) {
        // Without rows the message takes the focus, so that it does not leave the panel.
        if self.content.visible_child_name().as_deref() == Some("message") {
            self.blank.grab_focus();
        } else {
            self.view.grab_focus();
        }
    }

    fn has_focus(&self) -> bool {
        let rows = self.view.focus_child().is_some() || self.view.has_focus();
        rows || self.blank.has_focus()
    }

    /// The heading that sorts the rows, and whether the order is reversed.
    pub fn order(&self) -> (String, bool) {
        let sorter = self.view.sorter().and_downcast::<gtk::ColumnViewSorter>();
        let column = sorter.as_ref().and_then(|sorter| sorter.primary_sort_column());
        let name = column.and_then(|column| column.title()).unwrap_or_default();
        let reverse = sorter.is_some_and(|s| s.primary_sort_order() == gtk::SortType::Descending);
        (name.into(), reverse)
    }

    pub fn sort(&self, name: &str, reverse: bool) {
        let columns = self.view.columns();
        let column = (0..columns.n_items())
            .filter_map(|i| columns.item(i).and_downcast::<gtk::ColumnViewColumn>())
            .find(|c| c.title().is_some_and(|title| title == name));
        let order = if reverse { gtk::SortType::Descending } else { gtk::SortType::Ascending };
        if column.is_some() {
            self.view.sort_by_column(column.as_ref(), order);
        }
    }

    /// The address or the list of places has the focus.
    pub fn is_busy(&self) -> bool {
        let writing = self.bar.visible_child_name().is_some_and(|name| name == "address");
        writing || self.places_open()
    }

    pub fn open_places(&self) {
        self.places.popup();
    }

    pub fn places_open(&self) -> bool {
        self.places.is_active()
    }

    pub fn apply_options(self: &Rc<Self>, options: &Options) {
        self.insert_moves.set(options.insert_moves_down);
        self.time.set_visible(options.show_time);
        self.favourites.replace(favourites::list(&options.favourites));
        if self.folders_first.replace(options.folders_first) != options.folders_first {
            self.folder_order.changed(gtk::SorterChange::Different);
        }
        if self.hidden.replace(options.hidden_files) != options.hidden_files {
            self.start_reading(Then::Keep);
        }
    }

    /// The exact paths of the selected items.
    pub fn selected(&self) -> Vec<PathBuf> {
        let path = self.path();
        let items = self.selected_objects();
        let items = items.iter().filter(|object| !leads_up(&entry_of(*object)));
        items.map(|object| path.join(&entry_of(object).name)).collect()
    }

    fn objects(&self) -> impl Iterator<Item = glib::Object> {
        let count = if self.is_old.get() { 0 } else { self.selection.n_items() };
        (0..count).filter_map(|position| self.selection.item(position))
    }

    /// The panel as a function of both apps sees it.
    pub fn view(&self) -> View {
        let entries = self.objects().map(|object| entry_of(&object).clone());
        View {
            place: self.place(),
            entries: entries.filter(|entry| !leads_up(entry)).collect(),
            selected: self.selected(),
            marked: self.has_marks(),
            filter: self.filter.borrow().clone(),
        }
    }

    /// The person chose the items. Otherwise only the cursor is there.
    fn has_marks(&self) -> bool {
        self.marking.get() || self.selection.selection().size() > 1
    }

    /// Marks exactly these names.
    pub fn mark(self: &Rc<Self>, names: &HashSet<OsString>) {
        let there: HashSet<_> =
            self.objects().map(|object| entry_of(&object).name.clone()).collect();
        if !names.is_subset(&there) {
            // A server does not tell about new files.
            self.marking.set(true);
            return self.start_reading(Then::Names(names.clone()));
        }
        let marked = gtk::Bitset::new_empty();
        for (position, object) in (0..).zip(self.objects()) {
            if names.contains(&entry_of(&object).name) {
                marked.add(position);
            }
        }
        self.marking.set(!marked.is_empty());
        if marked.is_empty() {
            // Without marks the row with the cursor is the selected one.
            let cursor = self.find_focus().filter(|_| self.has_row_focus());
            marked.add(cursor.unwrap_or_else(|| self.selection.selection().minimum()));
        }
        self.selection.set_selection(&marked, &gtk::Bitset::new_range(0, self.selection.n_items()));
    }

    /// Shows only files that fit the pattern, as long as this folder is open.
    pub fn use_filter(self: &Rc<Self>, filter: String) {
        // A quick key must not reach a file that the filter hides.
        let pattern = Pattern::new(&filter);
        let hidden = gtk::Bitset::new_empty();
        for (position, object) in (0..).zip(self.objects()) {
            if !entry_of(&object).fits(&pattern) {
                hidden.add(position);
            }
        }
        self.selection.set_selection(&gtk::Bitset::new_empty(), &hidden);
        self.filter.replace(filter);
        self.start_reading(Then::Keep);
    }

    /// Lets the next letters find a name.
    pub fn start_jump(&self) {
        self.focus();
        self.jump.replace(Some(Jump::default()));
        self.show_count();
    }

    pub fn is_jumping(&self) -> bool {
        self.jump.borrow().is_some()
    }

    pub fn end_jump(&self) {
        if self.jump.take().is_some() {
            self.show_count();
        }
    }

    /// Goes to the name that the letters find. Marks stay.
    pub fn follow_jump(&self, step: Step) {
        let objects: Vec<_> = self.objects().collect();
        let entries: Vec<_> = objects.iter().map(entry_of).filter(|e| !leads_up(e)).collect();
        let names: Vec<&str> = entries.iter().map(|entry| entry.shown.as_str()).collect();
        // The row for the folder above is the first one.
        let up = objects.len() - names.len();
        let at = self.find_focus().and_then(|position| (position as usize).checked_sub(up));
        let found = self.jump.borrow_mut().as_mut().and_then(|j| j.follow(step, &names, at));
        drop(entries);
        if let Some(index) = found {
            let mut flags = gtk::ListScrollFlags::FOCUS;
            flags.set(gtk::ListScrollFlags::SELECT, !self.marking.get());
            self.view.scroll_to((index + up) as u32, None, flags, None);
        }
        self.show_count();
    }

    /// Whether the keys belong to the rows, and not to the address or another place.
    pub fn has_row_focus(&self) -> bool {
        let focus = self.root.root().and_then(|root| root.focus());
        focus.is_some_and(|widget| widget.is_ancestor(&self.content))
    }

    pub fn use_sizes(self: &Rc<Self>, sizes: &[(OsString, u64)]) {
        {
            let objects: Vec<_> = self.objects().collect();
            let entries: Vec<_> = objects.iter().map(entry_of).collect();
            self.sizes.borrow_mut().add(sizes.to_vec(), entries.iter().map(|entry| &**entry));
        }
        self.start_reading(Then::Keep);
    }

    /// Opens the folder of an item, and selects the item.
    pub fn open_item(self: &Rc<Self>, item: &Place) {
        let (Some(folder), Some(name)) = (item.parent(), item.path.file_name()) else { return };
        if folder != self.place() {
            self.trail.borrow_mut().leave(self.place());
        }
        // A filter could hide it.
        self.filter.take();
        self.show_place(folder, Then::Name(name.to_os_string()));
    }

    fn selected_objects(&self) -> Vec<glib::Object> {
        let set = self.selection.selection();
        let mut found = Vec::new();
        if self.is_old.get() {
            return found;
        }
        if let Some((iter, first)) = gtk::BitsetIter::init_first(&set) {
            found.extend(self.selection.item(first));
            for next in iter {
                found.extend(self.selection.item(next));
            }
        }
        found
    }

    /// The position of the row with the focus.
    fn find_focus(&self) -> Option<u32> {
        // The first cell knows its position, see `name_column`.
        let mut row = self.view.root().and_then(|root| root.focus());
        while let Some(widget) = row.take_if(|w| w.type_().name() != "GtkColumnViewRowWidget") {
            row = widget.parent();
        }
        row?.first_child()?.first_child()?.widget_name().parse().ok()
    }

    /// Marks the row with the focus or takes the mark away, and goes to the next row.
    pub fn toggle_selection(&self) {
        let selected = self.selection.selection();
        let position = self.find_focus().unwrap_or_else(|| selected.maximum());
        let Some(object) = self.selection.item(position) else { return };
        // The row that the arrow keys reached is selected, but nobody marked it yet.
        let is_only_reached =
            !self.marking.get() && selected.size() == 1 && selected.contains(position);
        let is_marked = selected.contains(position) && !is_only_reached;
        if is_marked || leads_up(&entry_of(&object)) {
            self.selection.unselect_item(position);
        } else {
            self.selection.select_item(position, false);
        }
        self.marking.set(!self.selection.selection().is_empty());
        let step = u32::from(self.insert_moves.get());
        self.focus_row(position.saturating_add(step));
    }

    fn focus_row(&self, position: u32) {
        let last = self.selection.n_items().saturating_sub(1);
        self.view.scroll_to(position.min(last), None, gtk::ListScrollFlags::FOCUS, None);
    }

    /// Moves without losing the marks. Returns whether there are marks and the key moves.
    pub fn move_past_marks(&self, key: &str) -> bool {
        if !self.marking.get() {
            return false;
        }
        let Some(position) = self.find_focus() else { return false };
        let page = self.count_rows_of_page();
        self.focus_row(match key {
            "Up" => position.saturating_sub(1),
            "Down" => position.saturating_add(1),
            "PageUp" => position.saturating_sub(page),
            "PageDown" => position.saturating_add(page),
            "Home" => 0,
            "End" => u32::MAX,
            _ => return false,
        });
        true
    }

    fn count_rows_of_page(&self) -> u32 {
        let row = self.view.root().and_then(|root| root.focus()).map_or(1, |row| row.height());
        u32::try_from(self.view.height() / row.max(1)).unwrap_or(1).saturating_sub(2).max(1)
    }

    fn open_row(self: &Rc<Self>, position: u32) {
        let object = self.selection.item(position).filter(|_| !self.is_old.get());
        let Some(object) = object else { return };
        let entry = entry_of(&object);
        if leads_up(&entry) {
            drop(entry);
            return self.go_up();
        }
        let path = self.path().join(&entry.name);
        if entry.folder {
            drop(entry);
            self.open_path(path);
        } else if archive::is_archive(&path) {
            drop(entry);
            self.selection.select_item(position, true);
            let _ = self.root.activate_action("win.open-archive", None);
        } else if !self.place.borrow().is_local() && media::find_kind(&path).is_some() {
            // The opened row is the selected one.
            self.selection.select_item(position, true);
            let _ = self.root.activate_action("win.view", None);
        } else if !self.place.borrow().is_local() {
            if let Some(call) = &*self.on_note.borrow() {
                call(ask::VIEW_OR_EDIT);
            }
        } else {
            if let Some((text, may_open)) = archive::check_file(&path) {
                if let Some(call) = &*self.on_note.borrow() {
                    call(text);
                }
                if !may_open {
                    return;
                }
            }
            let window = self.root.root().and_downcast::<gtk::Window>();
            gtk::FileLauncher::new(Some(&gio::File::for_path(path))).launch(
                window.as_ref(),
                gio::Cancellable::NONE,
                |_| {},
            );
        }
    }

    /// Opens a folder on the same computer and remembers the current one.
    pub fn open_path(self: &Rc<Self>, path: PathBuf) {
        self.open_place(self.place().with_path(path));
    }

    /// Opens a folder on any computer and remembers the current one.
    pub fn open_place(self: &Rc<Self>, place: Place) {
        self.bar.set_visible_child_name("crumbs");
        if place == self.place() {
            return;
        }
        self.trail.borrow_mut().leave(self.place());
        self.show_place(place, Then::Top);
    }

    /// Forgets a closed connection. With `new`, the panel shows the same folder there.
    pub fn forget_connection(
        self: &Rc<Self>,
        old: &Arc<Connection>,
        new: Option<&Arc<Connection>>,
    ) {
        self.trail.borrow_mut().forget_connection(old);
        let place = self.place();
        if place.uses(old) {
            let next = match new {
                Some(new) => Place::on(new, place.path),
                None => Place::local(ferro_common::home()),
            };
            self.show_place(next, Then::Top);
        }
    }

    pub fn go_home(self: &Rc<Self>) {
        self.open_path(self.home());
    }

    pub fn go_up(self: &Rc<Self>) {
        let item = archive::item_of(&self.place());
        if let (Some(parent), Some(name)) = (item.parent(), item.path.file_name()) {
            let name = Then::Name(name.to_os_string());
            self.trail.borrow_mut().leave(self.place());
            self.show_place(parent, name);
        }
    }

    pub fn go_back(self: &Rc<Self>) {
        let place = self.trail.borrow_mut().go_back(self.place());
        if let Some(place) = place {
            self.show_place(place, Then::Top);
        }
    }

    pub fn go_forward(self: &Rc<Self>) {
        let place = self.trail.borrow_mut().go_forward(self.place());
        if let Some(place) = place {
            self.show_place(place, Then::Top);
        }
    }

    pub fn edit_address(&self) {
        self.address.set_text(&self.shown_path().to_string_lossy());
        self.bar.set_visible_child_name("address");
        self.address.grab_focus();
    }

    fn show_place(self: &Rc<Self>, place: Place, then: Then) {
        let is_slow = !place.is_local();
        if place != self.place() {
            self.filter.take();
            self.sizes.take();
            self.jump.take();
            self.is_old.set(true);
        }
        *self.place.borrow_mut() = place;
        if is_slow {
            self.hide_rows();
        }
        self.start_reading(then);
    }

    /// The answer of a server can take a while, and the old rows belong to another folder.
    fn hide_rows(&self) {
        let has_focus = self.has_focus();
        self.had_focus.set(self.had_focus.get() || has_focus);
        self.message.set_text("Reading the folder…");
        self.content.set_visible_child_name("message");
        if has_focus {
            // GTK would give it to the other panel, and the next key would work there.
            self.blank.grab_focus();
        }
        self.store.remove_all();
        self.free.set_text("");
    }

    /// Reads the folder again soon. Many changes at once lead to one read.
    pub fn refresh(self: &Rc<Self>) {
        if self.reload.borrow().is_some() {
            return;
        }
        let weak = Rc::downgrade(self);
        let id = glib::timeout_add_local_once(Duration::from_millis(250), move || {
            if let Some(panel) = weak.upgrade() {
                panel.reload.borrow_mut().take();
                panel.start_reading(Then::Keep);
            }
        });
        *self.reload.borrow_mut() = Some(id);
    }

    /// Reads the folder again and selects this item, if it is here.
    pub fn show_item(self: &Rc<Self>, item: &Place) {
        if item.parent().is_some_and(|folder| folder == self.place())
            && let Some(name) = item.path.file_name()
        {
            self.start_reading(Then::Name(name.to_os_string()));
        }
    }

    /// Reads the folder again, and selects items that just got these names, if they are here.
    pub fn show_renamed(self: &Rc<Self>, folder: &Place, names: HashSet<OsString>) {
        if *folder == self.place() {
            self.start_reading(Then::Names(names));
        } else {
            self.refresh();
        }
    }

    fn start_reading(self: &Rc<Self>, then: Then) {
        let turn = self.turn.get() + 1;
        self.turn.set(turn);
        let (place, hidden) = (self.place(), self.hidden.get());
        if !matches!(then, Then::Keep) {
            self.show_crumbs();
            if let Some(call) = &*self.on_place.borrow() {
                call();
            }
            match place.server {
                Some(_) => *self.monitor.borrow_mut() = None,
                None => self.watch_folder(&place.path),
            }
            // Reading again before the end must not forget this.
            self.next.replace(Some(then));
        }
        let panel = Rc::clone(self);
        glib::spawn_future_local(async move {
            let result = slow::run(move || read_folder(&place, hidden)).await;
            if panel.turn.get() == turn {
                let broken = || Err("This folder cannot be opened.".to_string());
                let then = panel.next.take().unwrap_or(Then::Keep);
                panel.show_content(result.unwrap_or_else(broken), then);
            }
        });
    }

    fn watch_folder(self: &Rc<Self>, path: &Path) {
        let file = gio::File::for_path(path);
        let monitor =
            file.monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE).ok();
        if let Some(monitor) = &monitor {
            let weak = Rc::downgrade(self);
            monitor.connect_changed(move |_, _, _, _| {
                if let Some(panel) = weak.upgrade() {
                    panel.refresh();
                }
            });
        }
        *self.monitor.borrow_mut() = monitor;
    }

    fn show_content(&self, result: Shown, then: Then) {
        self.is_old.set(false);
        let had_focus = self.had_focus.take() || self.has_focus();
        let content = match result {
            Ok(mut content) => {
                let filter = Pattern::new(&self.filter.borrow());
                content.entries.retain(|entry| entry.fits(&filter));
                self.sizes.borrow().show_in(&mut content.entries);
                content
            }
            Err(text) => {
                self.store.remove_all();
                self.free.set_text("");
                self.message.set_text(&text);
                self.content.set_visible_child_name("message");
                if had_focus {
                    self.blank.grab_focus();
                }
                self.show_count();
                return;
            }
        };
        let keep: HashSet<OsString> = match then {
            Then::Top => HashSet::new(),
            Then::Name(name) => {
                self.marking.set(false);
                HashSet::from([name])
            }
            Then::Names(names) => names,
            Then::Keep => {
                self.selected_objects().iter().map(|object| entry_of(object).name.clone()).collect()
            }
        };
        let top = self.selection.selection().minimum();
        let reading_again = !keep.is_empty();

        let up = self.path().parent().is_some().then(up_entry);
        let entries = up.into_iter().chain(content.entries);
        let rows: Vec<_> = entries.map(glib::BoxedAnyObject::new).collect();
        self.store.splice(0, self.store.n_items(), &rows);
        if rows.is_empty() {
            self.message.set_text("This folder is empty.");
        }
        self.content.set_visible_child_name(if rows.is_empty() { "message" } else { "list" });
        self.free.set_text(
            &content.free.map(|free| format!("{} free", format::size(free))).unwrap_or_default(),
        );

        let selected = gtk::Bitset::new_empty();
        for position in 0..self.selection.n_items() {
            let found =
                self.selection.item(position).is_some_and(|o| keep.contains(&entry_of(&o).name));
            if found {
                selected.add(position);
            }
        }
        if !rows.is_empty() {
            let mut goal = if selected.is_empty() { 0 } else { selected.minimum() };
            if selected.is_empty() {
                self.marking.set(false);
                // The selected items are gone, so the next one takes their place.
                if reading_again && top != u32::MAX {
                    goal = top.min(self.selection.n_items() - 1);
                }
                selected.add(goal);
            }
            let all = gtk::Bitset::new_range(0, self.selection.n_items());
            let flags =
                if had_focus { gtk::ListScrollFlags::FOCUS } else { gtk::ListScrollFlags::NONE };
            if had_focus {
                // GTK would look for another place when the message with the focus is hidden.
                self.view.grab_focus();
            }
            self.view.scroll_to(goal, None, flags, None);
            self.selection.set_selection(&selected, &all);
        } else if had_focus {
            self.blank.grab_focus();
        }
        self.show_count();
    }

    fn show_count(&self) {
        let mut selected = self.selected_objects();
        let up = self.selection.item(0).is_some_and(|object| leads_up(&entry_of(&object)));
        let all = self.selection.n_items() as usize - usize::from(up);
        self.count.set_text(&match self.filter.borrow().as_str() {
            "" => format::items(all),
            filter => format!("{} · only {filter}", format::items(all)),
        });
        // While letters look for a name, the person must see them.
        let jump = self.jump.borrow();
        match &*jump {
            Some(jump) => {
                self.detail.add_css_class("jump");
                return self.detail.set_text(&jump.describe());
            }
            None => self.detail.remove_css_class("jump"),
        }
        if let [only] = selected.as_slice() {
            let entry = entry_of(only);
            self.detail.set_text(if leads_up(&entry) { "Folder above" } else { &entry.shown });
            return;
        }
        selected.retain(|object| !leads_up(&entry_of(object)));
        if selected.is_empty() {
            self.detail.set_text("");
            return;
        }
        let bytes =
            selected.iter().map(|o| entry_of(o)).filter(|e| e.has_size()).map(|e| e.size).sum();
        let mut text = format!("{} of {} selected", selected.len(), format::items(all));
        if bytes > 0 {
            text.push_str(&format!(", {}", format::size(bytes)));
        }
        self.detail.set_text(&text);
    }
}
