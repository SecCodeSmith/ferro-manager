//! Where a panel is and where it can go: buttons for disks and servers, and the path.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use ferro_common::tools::archive;
use ferro_remote::{Connection, Place};
use gtk::pango;
use gtk::prelude::*;

use super::Panel;
use crate::system;

/// Name, icon and folder of a button.
type Location = (String, &'static str, Place);

/// The location that holds the shown folder. The longest path is the most exact one.
fn find_current(all: &[Location], shown: &Place) -> Option<usize> {
    let depth = |place: &Place| {
        let holds = match &place.server {
            Some(server) => shown.uses(server),
            None => shown.is_local() && shown.path.starts_with(&place.path),
        };
        holds.then(|| place.path.components().count())
    };
    let holding = all.iter().enumerate().filter_map(|(i, (.., place))| Some((depth(place)?, i)));
    holding.max().map(|(_, index)| index)
}

impl Panel {
    pub(super) fn build_places_popover(self: &Rc<Self>) -> gtk::Popover {
        let list = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let popover = gtk::Popover::builder().child(&list).css_classes(["places"]).build();
        let weak = Rc::downgrade(self);
        popover.connect_closed(move |_| {
            if let Some(panel) = weak.upgrade() {
                panel.focus();
            }
        });
        for (name, icon, place) in self.list_locations() {
            let call = move |panel: &Rc<Self>| {
                panel.open_place(place.clone());
                panel.focus();
            };
            list.append(&self.build_place(&popover, &name, icon, call));
        }
        for one in self.favourites.borrow().iter().cloned() {
            let (name, tip) = (one.name.clone(), one.describe());
            let call = move |panel: &Rc<Self>| {
                panel.focus();
                if let Some(call) = &*panel.on_favourite.borrow() {
                    call(&one);
                }
            };
            let button = self.build_place(&popover, &name, "starred-symbolic", call);
            button.set_tooltip_text(Some(&tip));
            list.append(&button);
        }
        popover
    }

    /// A row of the list of places.
    fn build_place(
        self: &Rc<Self>,
        popover: &gtk::Popover,
        name: &str,
        icon: &str,
        call: impl Fn(&Rc<Self>) + 'static,
    ) -> gtk::Button {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.append(&gtk::Image::from_icon_name(icon));
        row.append(&gtk::Label::new(Some(name)));
        let button = gtk::Button::builder().child(&row).has_frame(false).build();
        let (weak, popover) = (Rc::downgrade(self), popover.downgrade());
        button.connect_clicked(move |_| {
            if let Some(popover) = popover.upgrade() {
                popover.popdown();
            }
            if let Some(panel) = weak.upgrade() {
                call(&panel);
            }
        });
        button
    }

    /// The disks of this computer and the open servers.
    fn list_locations(&self) -> Vec<Location> {
        let home = ("Home".into(), "user-home-symbolic", Place::local(ferro_common::home()));
        let disks = system::list_disks().into_iter();
        let mut places = vec![home];
        places.extend(disks.map(|(name, icon, path)| (name, icon, Place::local(path))));
        for server in &*self.servers.borrow() {
            let name = server.profile().name.clone();
            let place = Place::on(server, server.first_folder());
            places.push((name, "network-server-symbolic", place));
        }
        places
    }

    pub fn set_servers(self: &Rc<Self>, servers: &[Arc<Connection>]) {
        *self.servers.borrow_mut() = servers.to_vec();
        self.show_drives();
    }

    /// The buttons above the path. The one of the shown disk or server is marked.
    pub fn show_drives(self: &Rc<Self>) {
        while let Some(child) = self.drives.first_child() {
            self.drives.remove(&child);
        }
        let here = self.place().with_path(self.shown_path());
        let all = self.list_locations();
        let current = find_current(&all, &here);
        for (index, (name, icon, place)) in all.into_iter().enumerate() {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            row.append(&gtk::Image::from_icon_name(icon));
            // Only a disk has a short name, not the folder of the person or a server.
            let is_disk = place.is_local() && icon != "user-home-symbolic";
            let text =
                if is_disk { system::shorten_disk(&name, &place.path) } else { (&name).into() };
            let label = gtk::Label::builder().label(&*text).max_width_chars(16);
            row.append(&label.ellipsize(pango::EllipsizeMode::End).build());
            let button = gtk::Button::builder().child(&row).focusable(false).build();
            button.set_tooltip_text(Some(&name));
            if current == Some(index) {
                button.add_css_class("here");
            }
            let weak = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                if let Some(panel) = weak.upgrade() {
                    panel.open_place(place.clone());
                    panel.focus();
                }
            });
            self.drives.append(&button);
        }
    }

    pub(super) fn show_crumbs(self: &Rc<Self>) {
        while let Some(child) = self.crumbs.first_child() {
            self.crumbs.remove(&child);
        }
        let (place, home) = (self.place(), self.home());
        let (path, server) = (self.shown_path(), place.server);
        // The path on a server starts with the name of its connection.
        let start = |word: &str| match &server {
            Some(server) => server.profile().name.clone(),
            None => word.to_string(),
        };
        let mut steps: Vec<&Path> = path.ancestors().collect();
        steps.reverse();
        if path.starts_with(&home) {
            steps.retain(|step| step.starts_with(&home));
        }
        self.show_drives();
        let last = steps.len().saturating_sub(1);
        for (index, step) in steps.iter().enumerate() {
            let text = match step.file_name() {
                _ if *step == home => start("Home"),
                Some(name) => name.to_string_lossy().into_owned(),
                None => start(&system::name_root(step)),
            };
            if index > 0 {
                let arrow = gtk::Label::builder().label("›").css_classes(["arrow"]).build();
                self.crumbs.append(&arrow);
            }
            let label = gtk::Label::builder().label(&text).ellipsize(pango::EllipsizeMode::Middle);
            let label = label.max_width_chars(28).build();
            let button = gtk::Button::builder().child(&label).has_frame(false).build();
            button.set_focusable(false);
            if index == last {
                button.add_css_class("here");
            }
            let (weak, step) = (Rc::downgrade(self), step.to_path_buf());
            button.connect_clicked(move |_| {
                let Some(panel) = weak.upgrade() else { return };
                if index == last {
                    panel.edit_address();
                } else {
                    panel.open_path(archive::real_path(&step));
                    panel.focus();
                }
            });
            self.crumbs.append(&button);
        }
    }
}
