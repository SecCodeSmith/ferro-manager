//! The rows and columns of a panel.

use std::cell::{Cell, Ref};
use std::cmp::Ordering;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gio, glib, pango};

use crate::format;
use crate::list::Entry;
use crate::options::Options;

pub(super) fn entry_of(object: &impl IsA<glib::Object>) -> Ref<'_, Entry> {
    let boxed = object.upcast_ref::<glib::Object>().downcast_ref::<glib::BoxedAnyObject>();
    boxed.expect("every row is an entry").borrow()
}

/// The first row leads to the folder above. No file can have this name, and `selected` never
/// contains it, so no job can touch the folder above by accident.
const UP: &str = "..";

pub(super) fn leads_up(entry: &Entry) -> bool {
    entry.name == UP
}

/// The row that leads to the folder above.
pub(super) fn up_entry() -> Entry {
    Entry { name: UP.into(), shown: UP.into(), folder: true, link: None, size: 0, modified: None }
}

fn build_text_column(
    title: &str,
    text: impl Fn(&Entry) -> String + 'static,
    order: impl Fn(&Entry, &Entry) -> Ordering + 'static,
) -> gtk::ColumnViewColumn {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let label = gtk::Label::builder().xalign(1.0).css_classes(["figure"]).build();
        item.downcast_ref::<gtk::ListItem>().expect("list item").set_child(Some(&label));
    });
    factory.connect_bind(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let label = item.child().and_downcast::<gtk::Label>();
        if let (Some(object), Some(label)) = (item.item(), label) {
            label.set_text(&text(&entry_of(&object)));
        }
    });
    gtk::ColumnViewColumn::builder()
        .title(title)
        .factory(&factory)
        .sorter(&build_sorter(order))
        .build()
}

fn build_sorter(order: impl Fn(&Entry, &Entry) -> Ordering + 'static) -> gtk::CustomSorter {
    gtk::CustomSorter::new(move |a, b| order(&entry_of(a), &entry_of(b)).into())
}

fn choose_icon(entry: &Entry) -> gio::Icon {
    if leads_up(entry) {
        return gio::ThemedIcon::new("go-up-symbolic").upcast();
    }
    if entry.folder {
        return gio::ThemedIcon::new("folder-symbolic").upcast();
    }
    let (kind, _) = gio::content_type_guess(Some(entry.shown.as_str()), None::<&[u8]>);
    // Only one-colour icons, so that the list stays calm in every icon theme.
    let icon = gio::content_type_get_symbolic_icon(&kind);
    let names = icon.downcast_ref::<gio::ThemedIcon>().map(|icon| icon.names()).unwrap_or_default();
    let mut names: Vec<&str> =
        names.iter().map(|name| name.as_str()).filter(|name| name.ends_with("-symbolic")).collect();
    names.push("text-x-generic-symbolic");
    gio::ThemedIcon::from_names(&names).upcast()
}

fn build_name_column() -> gtk::ColumnViewColumn {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.append(&gtk::Image::new());
        let name = gtk::Label::builder().xalign(0.0).ellipsize(pango::EllipsizeMode::Middle);
        row.append(&name.build());
        let goal = gtk::Label::builder().xalign(0.0).ellipsize(pango::EllipsizeMode::End);
        row.append(&goal.css_classes(["quiet"]).build());
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        item.set_child(Some(&row));
        item.connect_position_notify(move |item| {
            if let Some(row) = item.child() {
                row.set_widget_name(&item.position().to_string());
            }
        });
    });
    factory.connect_bind(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let (Some(object), Some(row)) = (item.item(), item.child()) else { return };
        row.set_widget_name(&item.position().to_string());
        let entry = entry_of(&object);
        let image = row.first_child().and_downcast::<gtk::Image>().expect("icon");
        let name = image.next_sibling().and_downcast::<gtk::Label>().expect("name");
        let goal = name.next_sibling().and_downcast::<gtk::Label>().expect("goal");
        image.set_from_gicon(&choose_icon(&entry));
        if entry.folder {
            row.add_css_class("folder");
        } else {
            row.remove_css_class("folder");
        }
        name.set_text(&entry.shown);
        goal.set_visible(entry.link.is_some());
        if let Some(link) = &entry.link {
            goal.set_text(&format!("link to {}", link.to_string_lossy()));
        }
    });
    let column = gtk::ColumnViewColumn::builder().title("Name").factory(&factory).expand(true);
    column.sorter(&build_sorter(|a, b| format::compare_names(&a.shown, &b.shown))).build()
}

fn build_size_column() -> gtk::ColumnViewColumn {
    let text = |entry: &Entry| match entry {
        _ if leads_up(entry) => "Up".to_string(),
        _ if entry.folder => "Folder".to_string(),
        _ if entry.link.is_some() => "Link".to_string(),
        _ => format::size(entry.size),
    };
    build_text_column("Size", text, |a, b| a.size.cmp(&b.size))
}

fn build_time_column() -> gtk::ColumnViewColumn {
    let text = |entry: &Entry| entry.modified.map(format::time).unwrap_or_default();
    build_text_column("Modified", text, |a, b| a.modified.cmp(&b.modified))
}

/// The table of a panel, with the parts that the panel changes later.
pub(super) struct Table {
    pub store: gio::ListStore,
    pub selection: gtk::MultiSelection,
    pub view: gtk::ColumnView,
    pub time: gtk::ColumnViewColumn,
    pub folder_order: gtk::CustomSorter,
    pub folders_first: Rc<Cell<bool>>,
}

impl Table {
    pub fn new(options: &Options) -> Self {
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        let view = gtk::ColumnView::builder()
            .show_row_separators(false)
            .show_column_separators(true)
            .enable_rubberband(true)
            .vexpand(true)
            .build();
        let name = build_name_column();
        view.append_column(&name);
        view.append_column(&build_size_column());
        let time = build_time_column();
        time.set_visible(options.show_time);
        view.append_column(&time);
        view.sort_by_column(Some(&name), gtk::SortType::Ascending);

        // Folders first, then the order that the headings choose.
        let order = gtk::MultiSorter::new();
        let folders_first = Rc::new(Cell::new(options.folders_first));
        let first = Rc::clone(&folders_first);
        let folder_order = build_sorter(move |a, b| {
            leads_up(b).cmp(&leads_up(a)).then_with(|| match first.get() {
                true => b.folder.cmp(&a.folder),
                false => Ordering::Equal,
            })
        });
        order.append(folder_order.clone());
        order.append(view.sorter().expect("the view sorts"));
        let sorted = gtk::SortListModel::new(Some(store.clone()), Some(order));
        let selection = gtk::MultiSelection::new(Some(sorted));
        view.set_model(Some(&selection));

        Self { store, selection, view, time, folder_order, folders_first }
    }
}
