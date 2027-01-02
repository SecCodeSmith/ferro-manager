//! Shows the functions that both apps share, see `ferro_common::tools`.

use std::collections::HashSet;
use std::ffi::OsString;

use ferro_common::tools::{
    self, Answer, Answers, Context, Field, Form, Next, Watch, Work, archive,
};

use super::connections::{Form as Grid, choose, row, scrolling};
use super::*;
use crate::sheet::Then;

/// GTK would change the check with Enter. Here Space does that, and Enter always sends a form.
fn send_with_enter(check: &gtk::CheckButton) {
    let keys = gtk::ShortcutController::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let send = gtk::NamedAction::new("default.activate");
    let enter = gtk::ShortcutTrigger::parse_string("Return|KP_Enter");
    keys.add_shortcut(gtk::Shortcut::new(enter, Some(send)));
    check.add_controller(keys);
}

/// Reads one field of a form.
type Read = Box<dyn Fn() -> Answer>;

impl App {
    fn context(&self) -> Context {
        Context {
            here: self.active_panel().view(),
            other: self.other_panel().view(),
            options: self.options.borrow().clone(),
            state: self.engine.state_dir().into(),
        }
    }

    pub(super) fn start_tool(self: &Rc<Self>, command: &str) {
        match tools::start(command, &self.context()) {
            Some(next) => self.follow(next),
            None => debug_assert!(false, "unknown command {command}"),
        }
    }

    /// Opens the selected archive, which the panel asks for.
    pub(super) fn open_archive(self: &Rc<Self>) {
        let panel = self.active_panel();
        if let Some(path) = panel.selected().into_iter().next() {
            self.follow(archive::open(&panel.place().with_path(path), self.engine.state_dir()));
        }
    }

    /// Does what a function wants next.
    pub(super) fn follow(self: &Rc<Self>, next: Next) {
        match next {
            Next::Nothing => {}
            // Only a button has a form to show again.
            Next::Note(text) | Next::Again(text) => self.show_note(&text, None),
            Next::Ask(form) => self.show_form(form),
            Next::Work(work) => self.start_work(work),
            Next::Open(place) => self.active_panel().open_place(place),
            Next::ShowItem(item) => self.active_panel().open_item(&item),
            Next::OpenSaved { server, path } => {
                self.open_on_server(&server, path);
            }
            Next::Mark { here, other, note } => {
                self.active_panel().mark(&here);
                if let Some(other) = other {
                    self.other_panel().mark(&other);
                }
                self.show_note(&note, None);
            }
            Next::Filter(filter) => self.active_panel().use_filter(filter),
            Next::Sizes { place, sizes, note } => {
                let panels = self.panels.iter().filter(|panel| panel.place() == place);
                panels.for_each(|panel| panel.use_sizes(&sizes));
                self.show_note(&note, None);
            }
            Next::Run(request, sources) => self.plan_job(request, sources),
            Next::Done(text) => {
                self.show_note(&text, None);
                self.panels.iter().for_each(|panel| panel.refresh());
            }
            Next::Renamed { folder, names, note } => {
                self.show_note(&note, None);
                self.show_renamed(&folder, names);
            }
            Next::Change(change, note) => {
                self.show_note(&note, None);
                // It says so if the settings cannot be saved.
                self.change_options(change);
            }
        }
    }

    /// Reads both panels again after several items got new names.
    pub(super) fn show_renamed(self: &Rc<Self>, folder: &Place, names: HashSet<OsString>) {
        self.other_panel().refresh();
        self.active_panel().show_renamed(folder, names);
    }

    fn show_form(self: &Rc<Self>, form: Form) {
        let mut sheet = Sheet::new(&form.title, &form.text);
        let grid = Grid::new();
        sheet.add(&grid.grid);
        let (mut reads, mut lists) = (Vec::<Read>::new(), Vec::new());
        let mut first: Option<gtk::Widget> = None;
        for field in form.fields {
            let (widget, read): (Option<gtk::Widget>, Read) = match field {
                Field::Text { name, value, hint } => {
                    let entry = grid.entry(&name, &value, &hint);
                    let text = entry.clone();
                    (Some(entry.upcast()), Box::new(move || Answer::Text(text.text().into())))
                }
                Field::Check { name, on } => {
                    let check = gtk::CheckButton::builder().label(&name).active(on).build();
                    send_with_enter(&check);
                    grid.add("", &check);
                    let on = check.clone();
                    (Some(check.upcast()), Box::new(move || Answer::On(on.is_active())))
                }
                Field::Choice { name, values, at } => {
                    let values: Vec<&str> = values.iter().map(String::as_str).collect();
                    let ways = gtk::DropDown::from_strings(&values);
                    ways.set_selected(at as u32);
                    grid.add(&name, &ways);
                    let at = ways.clone();
                    (Some(ways.upcast()), Box::new(move || Answer::At(at.selected() as usize)))
                }
                Field::List { rows } => {
                    let list = gtk::ListBox::builder();
                    let list = list.selection_mode(gtk::SelectionMode::Browse).build();
                    rows.iter().for_each(|(name, remark)| list.append(&row(name, remark, "")));
                    sheet.add(&scrolling(&list));
                    lists.push(list.clone());
                    let at = move || list.selected_row().map_or(0, |row| row.index() as usize);
                    (None, Box::new(move || Answer::At(at())))
                }
                Field::Facts { rows } => {
                    sheet.add(&build_fact_list(rows.into_iter()));
                    (None, Box::new(|| Answer::Nothing))
                }
            };
            first = first.or(widget);
            reads.push(read);
        }
        sheet.button(&self.sheets, form.close, Look::Plain, || {});
        let reads = Rc::new(reads);
        for button in form.buttons {
            let (app, reads, call) = (Rc::downgrade(self), Rc::clone(&reads), button.call);
            sheet.submit(&self.sheets, &button.name, button.look, move || {
                let next = call(&Answers(reads.iter().map(|read| read()).collect()));
                let app = app.clone();
                async move {
                    match next {
                        Next::Again(reason) => Err(reason),
                        next => Ok(Box::new(move || {
                            if let Some(app) = app.upgrade() {
                                app.follow(next);
                            }
                        }) as Then),
                    }
                }
            });
        }
        // Without fields there would be a gap.
        grid.grid.set_visible(first.is_some());
        if let Some(widget) = &first {
            sheet.focus_on(widget);
        }
        for list in &lists {
            sheet.leave_list_with_tab(list);
            if first.is_none() {
                choose(&mut sheet, list, 0);
            }
        }
        self.sheets.show(sheet);
    }

    fn start_work(self: &Rc<Self>, work: Work) {
        let watch = Arc::new(Watch::default());
        let mut sheet = Sheet::new(&work.title, "");
        let text = paragraph("");
        sheet.add(&text);
        let hint = paragraph("Ferro can close after this. Wait, or stop it here.");
        hint.set_visible(false);
        sheet.add(&hint);
        let stopped = Arc::clone(&watch);
        sheet.button(&self.sheets, work.stop, Look::Plain, move || stopped.stop());
        let root = sheet.root();
        self.sheets.show(sheet);

        let (weak, told) = (text.downgrade(), Arc::clone(&watch));
        glib::timeout_add_local(Duration::from_millis(150), move || match weak.upgrade() {
            // The window is closed after the work ended or was stopped.
            Some(text) if !told.is_stopped() && text.root().is_some() => {
                text.set_text(&told.text());
                glib::ControlFlow::Continue
            }
            _ => glib::ControlFlow::Break,
        });
        self.work.borrow_mut().push((Arc::clone(&watch), hint));
        let (app, seen, run) = (Rc::clone(self), Arc::clone(&watch), work.run);
        glib::spawn_future_local(async move {
            let next = slow::run(move || run(&seen)).await.unwrap_or(Next::Nothing);
            app.work.borrow_mut().retain(|(other, _)| !Arc::ptr_eq(other, &watch));
            app.sheets.dismiss(&root);
            if work.keeps_partial || !watch.is_stopped() {
                app.follow(next);
            }
        });
    }

    /// Lets the next letters find a name in the active panel.
    pub(super) fn start_jump(self: &Rc<Self>) {
        self.active_panel().start_jump();
    }
}
