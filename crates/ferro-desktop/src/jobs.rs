//! Running jobs: progress, questions and results.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ferro_common::ask::{self, Reply};
use ferro_common::work::{About, Meter, RunningJob};
use ferro_core::{Event, Outcome, Phase, Question, Report};
use ferro_remote::Connection;
use gtk::prelude::*;
use gtk::{glib, pango};

use crate::format;
use crate::sheet::{Look, Sheet, Sheets, paragraph};

struct Row {
    root: gtk::Box,
    title: gtk::Label,
    detail: gtk::Label,
    bar: gtk::ProgressBar,
    pause: gtk::Button,
}

struct Running {
    job: Box<dyn RunningJob>,
    about: About,
    row: Row,
    meter: Cell<Meter>,
    asked: Cell<bool>,
}

type Ended = Box<dyn Fn(&About, &Report, Option<i64>)>;

pub struct Jobs {
    pub list: gtk::Box,
    sheets: Rc<Sheets>,
    running: RefCell<Vec<Rc<Running>>>,
    on_end: RefCell<Option<Ended>>,
}

impl Jobs {
    pub fn new(sheets: Rc<Sheets>) -> Rc<Self> {
        let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
        list.add_css_class("jobs");
        list.set_visible(false);
        let jobs =
            Rc::new(Self { list, sheets, running: RefCell::default(), on_end: RefCell::default() });
        let weak = Rc::downgrade(&jobs);
        glib::timeout_add_local(Duration::from_millis(100), move || match weak.upgrade() {
            Some(jobs) => {
                jobs.update();
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
        jobs
    }

    pub fn connect_end(&self, call: impl Fn(&About, &Report, Option<i64>) + 'static) {
        *self.on_end.borrow_mut() = Some(Box::new(call));
    }

    pub fn count(&self) -> usize {
        self.running.borrow().len()
    }

    /// Whether a running copy needs this connection.
    pub fn use_connection(&self, server: &Arc<Connection>) -> bool {
        self.running.borrow().iter().any(|running| running.job.ends().use_connection(server))
    }

    pub fn cancel_all(&self) {
        for running in self.running.borrow().iter() {
            running.job.cancel();
        }
    }

    /// The running jobs with their buttons, for the keyboard.
    pub fn show_list(&self) {
        let running = self.running.borrow().clone();
        let text = if running.is_empty() { "Nothing is running." } else { "" };
        let mut sheet = Sheet::new("Running jobs", text);
        let root = sheet.root();
        let mut first = None;
        for running in &running {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            row.add_css_class("fact-row");
            let title = running.row.title.text();
            let title = gtk::Label::builder().label(title).xalign(0.0).max_width_chars(44);
            row.append(&title.hexpand(true).ellipsize(pango::EllipsizeMode::Middle).build());
            let paused = running.job.progress().phase == Phase::Paused;
            let pause = gtk::Button::with_label(if paused { "Continue" } else { "Pause" });
            let cancel = gtk::Button::with_label("Cancel job");
            for (button, stop) in [(&pause, false), (&cancel, true)] {
                let (running, sheets) = (Rc::clone(running), Rc::downgrade(&self.sheets));
                let root = root.clone();
                button.connect_clicked(move |_| {
                    if let Some(sheets) = sheets.upgrade() {
                        sheets.dismiss(&root);
                    }
                    if stop {
                        running.job.cancel();
                    } else {
                        running.job.toggle_pause();
                    }
                });
                row.append(button);
            }
            first.get_or_insert(pause);
            sheet.add(&row);
        }
        sheet.button(&self.sheets, "Close", Look::Plain, || {});
        if let Some(first) = first {
            sheet.focus_on(&first);
        }
        self.sheets.show(sheet);
    }

    pub fn add_job(self: &Rc<Self>, job: Box<dyn RunningJob>, about: About) {
        let title = gtk::Label::builder().xalign(0.0).ellipsize(pango::EllipsizeMode::Middle);
        let title = title.hexpand(true).css_classes(["job-title"]).build();
        let detail = gtk::Label::builder().xalign(1.0).css_classes(["figure", "quiet"]).build();
        let bar = gtk::ProgressBar::new();
        let pause = gtk::Button::from_icon_name("media-playback-pause-symbolic");
        let cancel = gtk::Button::from_icon_name("process-stop-symbolic");
        cancel.set_tooltip_text(Some("Cancel"));
        for button in [&pause, &cancel] {
            button.set_has_frame(false);
            button.set_valign(gtk::Align::Center);
        }

        let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        line.append(&title);
        line.append(&detail);
        let text = gtk::Box::new(gtk::Orientation::Vertical, 6);
        text.set_hexpand(true);
        text.append(&line);
        text.append(&bar);
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        root.add_css_class("job");
        root.append(&text);
        root.append(&pause);
        root.append(&cancel);

        let row = Row { root: root.clone(), title, detail, bar, pause: pause.clone() };
        let running =
            Rc::new(Running { job, about, row, meter: Cell::default(), asked: Cell::new(false) });
        let weak = Rc::downgrade(&running);
        pause.connect_clicked(move |_| {
            if let Some(running) = weak.upgrade() {
                running.job.toggle_pause();
            }
        });
        let weak = Rc::downgrade(&running);
        cancel.connect_clicked(move |_| {
            if let Some(running) = weak.upgrade() {
                running.job.cancel();
            }
        });
        self.running.borrow_mut().push(running);
        // A job that ends at once would only flicker.
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_millis(300), move || {
            if let Some(jobs) = weak.upgrade()
                && jobs.running.borrow().iter().any(|running| running.row.root == root)
            {
                jobs.list.append(&root);
                jobs.list.set_visible(true);
            }
        });
    }

    fn update(self: &Rc<Self>) {
        let all = self.running.borrow().clone();
        for running in all {
            running.show();
            while let Some(event) = running.job.try_event() {
                match event {
                    Event::Question(question) => self.show_question(&running, &question),
                    Event::Ended => self.handle_end(&running),
                }
            }
        }
    }

    fn handle_end(&self, running: &Rc<Running>) {
        self.running.borrow_mut().retain(|other| !Rc::ptr_eq(other, running));
        if running.row.root.parent().is_some() {
            self.list.remove(&running.row.root);
        }
        self.list.set_visible(self.list.first_child().is_some());
        let Some(report) = running.job.report() else { return };
        if let Some(call) = &*self.on_end.borrow() {
            call(&running.about, &report, running.job.undo_id());
        }
        if report.failed() > 0 && !matches!(report.outcome, Outcome::Stopped(_)) {
            self.show_failures(&report);
        }
    }

    fn show_failures(&self, report: &Report) {
        let (title, text) = ask::describe_failures(report.failed());
        let mut sheet = Sheet::new(&title, text);
        sheet.add(&build_fact_list(ask::failure_rows(report)));
        sheet.button(&self.sheets, "Close", Look::Main, || {});
        self.sheets.show(sheet);
    }

    fn show_question(&self, running: &Rc<Running>, question: &Question) {
        running.asked.set(true);
        let ask = ask::describe_question(&*running.job, question);
        let mut sheet = Sheet::new(&ask.title, &ask.text);
        if !ask.sides.is_empty() {
            let cards = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            cards.set_homogeneous(true);
            ask.sides.iter().for_each(|side| cards.append(&build_card(side)));
            sheet.add(&cards);
        }
        let all = ask.all.map(gtk::CheckButton::with_label);
        if let Some(all) = &all {
            all.add_css_class("all");
            sheet.add(all);
        }
        for (name, look, reply) in ask.buttons {
            let (running, all) = (Rc::clone(running), all.clone());
            sheet.button(&self.sheets, name, look, move || {
                let for_all = all.as_ref().is_some_and(gtk::CheckButton::is_active);
                match reply {
                    Reply::Answer(answer) => running.job.answer(answer, for_all),
                    Reply::CancelJob => running.job.cancel(),
                }
                running.asked.set(false);
            });
        }
        self.sheets.show(sheet);
    }
}

impl Running {
    fn show(&self) {
        let progress = self.job.progress();
        let about = &self.about;
        self.row.title.set_text(&format::describe_running_job(
            about.kind,
            &about.what,
            about.target.as_deref(),
        ));

        let mut meter = self.meter.get();
        let (part, detail) = meter.measure(&progress);
        self.meter.set(meter);
        self.row.bar.set_fraction(part);
        self.row.detail.set_text(&detail);

        let paused = progress.phase == Phase::Paused;
        self.row.pause.set_icon_name(if paused {
            "media-playback-start-symbolic"
        } else {
            "media-playback-pause-symbolic"
        });
        self.row.pause.set_tooltip_text(Some(if paused { "Continue" } else { "Pause" }));
        self.row.pause.set_sensitive(!self.asked.get());
    }
}

/// One side of a conflict.
fn build_card(side: &[String; 4]) -> gtk::Box {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 4);
    card.add_css_class("card");
    for (text, class) in side.iter().zip(["role", "fact", "fact", "quiet"]) {
        let label = gtk::Label::builder().label(text).xalign(0.0).css_classes([class]);
        card.append(&label.ellipsize(pango::EllipsizeMode::Middle).max_width_chars(30).build());
    }
    card
}

/// A scrolling list of a path or name with a remark.
pub fn build_fact_list(rows: impl Iterator<Item = (String, String)>) -> gtk::ScrolledWindow {
    const MOST: usize = 500;
    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let mut left = 0;
    for (index, (name, remark)) in rows.enumerate() {
        if index >= MOST {
            left += 1;
            continue;
        }
        let row = gtk::Box::new(gtk::Orientation::Vertical, 2);
        row.add_css_class("fact-row");
        row.set_focusable(true);
        let name = gtk::Label::builder().label(&name).xalign(0.0).max_width_chars(56);
        row.append(&name.ellipsize(pango::EllipsizeMode::Start).build());
        if !remark.is_empty() {
            let remark = gtk::Label::builder().label(&remark).xalign(0.0).css_classes(["quiet"]);
            row.append(&remark.wrap(true).max_width_chars(56).build());
        }
        list.append(&row);
    }
    if left > 0 {
        list.append(&paragraph(&format!("and {left} more")));
    }
    gtk::ScrolledWindow::builder()
        .child(&list)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .max_content_height(280)
        .css_classes(["facts"])
        .build()
}
