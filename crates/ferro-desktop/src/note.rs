//! The line below the panels that says what happened.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::glib;
use gtk::prelude::*;

pub struct Note {
    pub root: gtk::Box,
    text: gtk::Label,
    undo: gtk::Button,
    /// The job that the button undoes.
    job: Cell<Option<i64>>,
    timer: RefCell<Option<glib::SourceId>>,
}

impl Note {
    pub fn new() -> Rc<Self> {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        root.add_css_class("note");
        root.set_visible(false);
        let text = gtk::Label::builder().xalign(0.0).hexpand(true);
        let text = text.ellipsize(gtk::pango::EllipsizeMode::End).build();
        let undo = gtk::Button::builder().label("Undo").build();
        root.append(&text);
        root.append(&undo);
        Rc::new(Self { root, text, undo, job: Cell::new(None), timer: RefCell::default() })
    }

    /// Shows a text for a while. With a job it also offers undo.
    pub fn show(self: &Rc<Self>, text: &str, job: Option<i64>) {
        self.text.set_text(text);
        self.text.set_tooltip_text(Some(text));
        self.job.set(job);
        self.undo.set_visible(job.is_some());
        self.root.set_visible(true);
        if let Some(timer) = self.timer.borrow_mut().take() {
            timer.remove();
        }
        let weak = Rc::downgrade(self);
        let timer = glib::timeout_add_local_once(Duration::from_secs(12), move || {
            if let Some(note) = weak.upgrade() {
                note.timer.borrow_mut().take();
                note.hide();
            }
        });
        *self.timer.borrow_mut() = Some(timer);
    }

    pub fn hide(&self) {
        self.root.set_visible(false);
    }

    /// Runs with the number of the job when undo is pressed.
    pub fn connect_undo(self: &Rc<Self>, call: impl Fn(i64) + 'static) {
        let weak = Rc::downgrade(self);
        self.undo.connect_clicked(move |_| {
            if let Some(note) = weak.upgrade()
                && let Some(job) = note.job.get()
            {
                note.hide();
                call(job);
            }
        });
    }
}
