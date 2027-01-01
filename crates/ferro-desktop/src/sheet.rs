//! Questions and messages inside the window.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::Future;
use std::rc::Rc;

pub use ferro_common::ask::Look;
use gtk::prelude::*;
use gtk::{gdk, glib};

type Call = Box<dyn Fn()>;
/// What a form does after it was closed.
pub type Then = Box<dyn FnOnce()>;

/// A question or a message. The first button is the one that changes nothing: Escape presses it.
pub struct Sheet {
    root: gtk::Box,
    content: gtk::Box,
    buttons: gtk::Box,
    safe: Option<gtk::Button>,
    focus: Option<gtk::Widget>,
    /// A later button does not take the focus.
    has_chosen_focus: bool,
    /// Enter in a text field presses it.
    main: Option<gtk::Button>,
}

impl Sheet {
    pub fn new(title: &str, text: &str) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.add_css_class("sheet");
        root.set_halign(gtk::Align::Center);
        root.set_valign(gtk::Align::Center);
        let title = gtk::Label::builder()
            .label(title)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .xalign(0.0)
            .max_width_chars(48)
            .css_classes(["title"])
            .build();
        root.append(&title);
        if !text.is_empty() {
            root.append(&paragraph(text));
        }
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&content);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        buttons.add_css_class("buttons");
        buttons.set_halign(gtk::Align::End);
        root.append(&buttons);
        Self {
            root,
            content,
            buttons,
            safe: None,
            focus: None,
            has_chosen_focus: false,
            main: None,
        }
    }

    pub fn add(&self, child: &impl IsA<gtk::Widget>) {
        self.content.append(child);
    }

    /// Adds a button. The sheet closes before `call` runs.
    pub fn button(
        &mut self,
        sheets: &Rc<Sheets>,
        text: &str,
        look: Look,
        call: impl Fn() + 'static,
    ) {
        let button = self.add_button_widget(text, look);
        let sheets = Rc::downgrade(sheets);
        let root = self.root.clone();
        button.connect_clicked(move |_| {
            if let Some(sheets) = sheets.upgrade() {
                sheets.dismiss(&root);
            }
            call();
        });
    }

    fn add_button_widget(&mut self, text: &str, look: Look) -> gtk::Button {
        let button = gtk::Button::builder().label(text).build();
        match look {
            Look::Plain => {}
            Look::Main => button.add_css_class("main"),
            Look::Danger => button.add_css_class("danger"),
        }
        self.buttons.append(&button);
        if self.safe.is_none() {
            self.safe = Some(button.clone());
        }
        if look == Look::Main {
            self.main = Some(button.clone());
        }
        if !self.has_chosen_focus && (self.focus.is_none() || look == Look::Main) {
            self.focus = Some(button.clone().upcast());
        }
        button
    }

    /// Adds a button that sends a form. The sheet stays open and shows the text if `call` fails.
    pub fn submit<F>(
        &mut self,
        sheets: &Rc<Sheets>,
        text: &str,
        look: Look,
        call: impl Fn() -> F + 'static,
    ) where
        F: Future<Output = Result<Then, String>> + 'static,
    {
        let button = self.add_button_widget(text, look);
        let error = paragraph("");
        error.add_css_class("error");
        error.set_visible(false);
        self.root.insert_child_after(&error, Some(&self.content));
        let (sheets, root) = (Rc::downgrade(sheets), self.root.clone());
        button.connect_clicked(move |button| {
            let (work, sheets) = (call(), sheets.clone());
            let (root, error, button) = (root.clone(), error.clone(), button.clone());
            button.set_sensitive(false);
            glib::spawn_future_local(async move {
                let result = work.await;
                button.set_sensitive(true);
                let Some(sheets) = sheets.upgrade() else { return };
                match result {
                    // After Escape nobody waits for the result any more.
                    Ok(then) => {
                        if sheets.dismiss(&root) {
                            then();
                        }
                    }
                    Err(text) => {
                        error.set_text(&text);
                        error.set_visible(true);
                    }
                }
            });
        });
    }

    /// Gives the focus to this widget at first.
    pub fn focus_on(&mut self, widget: &impl IsA<gtk::Widget>) {
        self.has_chosen_focus = true;
        self.focus = Some(widget.clone().upcast());
    }

    /// Lets Tab leave a list at once. GTK would go through every row, and the arrow keys do that.
    pub fn leave_list_with_tab(&self, list: &gtk::ListBox) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (weak, buttons, main) = (list.downgrade(), self.buttons.downgrade(), self.main.clone());
        keys.connect_key_pressed(move |_, key, _, _| {
            let (Some(list), Some(buttons)) = (weak.upgrade(), buttons.upgrade()) else {
                return glib::Propagation::Proceed;
            };
            let forward = gtk::DirectionType::TabForward;
            let scroll = list.ancestor(gtk::ScrolledWindow::static_type());
            let next = scroll.and_then(|scroll| scroll.next_sibling());
            let moved = match key {
                gdk::Key::Tab => {
                    next.is_some_and(|next| next.child_focus(forward))
                        || buttons.child_focus(forward)
                }
                gdk::Key::ISO_Left_Tab => main.as_ref().is_some_and(|main| main.grab_focus()),
                _ => false,
            };
            if moved { glib::Propagation::Stop } else { glib::Propagation::Proceed }
        });
        list.add_controller(keys);
    }

    /// Lets Escape's button have the focus, for questions that need a careful look.
    pub fn focus_safe(&mut self) {
        self.focus = self.safe.clone().map(Cast::upcast);
    }

    /// Identifies the sheet for [`Sheets::dismiss`].
    pub fn root(&self) -> gtk::Box {
        self.root.clone()
    }
}

pub fn paragraph(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .xalign(0.0)
        .max_width_chars(56)
        .css_classes(["text"])
        .build()
}

/// Shows one sheet at a time. Later ones wait.
pub struct Sheets {
    pub overlay: gtk::Overlay,
    under: gtk::Widget,
    shade: gtk::Box,
    open: RefCell<Option<Sheet>>,
    queue: RefCell<VecDeque<Sheet>>,
    on_empty: RefCell<Option<Call>>,
}

impl Sheets {
    pub fn new(under: &impl IsA<gtk::Widget>) -> Rc<Self> {
        let shade = gtk::Box::new(gtk::Orientation::Vertical, 0);
        shade.add_css_class("shade");
        shade.set_visible(false);
        let overlay = gtk::Overlay::builder().child(under).build();
        overlay.add_overlay(&shade);
        let sheets = Rc::new(Self {
            overlay,
            under: under.clone().upcast(),
            shade,
            open: RefCell::default(),
            queue: RefCell::default(),
            on_empty: RefCell::default(),
        });
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(&sheets);
        keys.connect_key_pressed(move |_, key, _, _| {
            if key != gdk::Key::Escape {
                return glib::Propagation::Proceed;
            }
            let safe = weak.upgrade().and_then(|s| s.open.borrow().as_ref()?.safe.clone());
            if let Some(button) = safe {
                button.emit_clicked();
            }
            glib::Propagation::Stop
        });
        sheets.shade.add_controller(keys);
        sheets
    }

    /// Runs when the last sheet was closed.
    pub fn connect_empty(&self, call: impl Fn() + 'static) {
        *self.on_empty.borrow_mut() = Some(Box::new(call));
    }

    pub fn is_open(&self) -> bool {
        self.open.borrow().is_some()
    }

    pub fn show(&self, sheet: Sheet) {
        if self.is_open() {
            self.queue.borrow_mut().push_back(sheet);
            return;
        }
        sheet.root.set_vexpand(true);
        self.shade.append(&sheet.root);
        self.shade.set_visible(true);
        self.under.set_sensitive(false);
        let (focus, main) = (sheet.focus.clone(), sheet.main.clone());
        *self.open.borrow_mut() = Some(sheet);
        if let Some(window) = self.overlay.root().and_downcast::<gtk::Window>() {
            window.set_default_widget(main.as_ref());
        }
        if let Some(widget) = focus {
            widget.grab_focus();
        }
    }

    /// Closes this sheet, or takes it out of the queue. Returns whether it was there.
    pub fn dismiss(&self, root: &gtk::Box) -> bool {
        if self.open.borrow().as_ref().is_some_and(|sheet| sheet.root == *root) {
            self.close();
            return true;
        }
        let mut queue = self.queue.borrow_mut();
        let before = queue.len();
        queue.retain(|sheet| sheet.root != *root);
        queue.len() < before
    }

    pub fn close(&self) {
        if let Some(sheet) = self.open.borrow_mut().take() {
            self.shade.remove(&sheet.root);
        }
        let next = self.queue.borrow_mut().pop_front();
        if let Some(sheet) = next {
            self.show(sheet);
            return;
        }
        self.shade.set_visible(false);
        self.under.set_sensitive(true);
        if let Some(call) = &*self.on_empty.borrow() {
            call();
        }
    }
}
