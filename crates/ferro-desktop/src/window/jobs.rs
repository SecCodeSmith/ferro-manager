//! Starting, confirming and undoing jobs.

use super::*;

impl App {
    // ----- Jobs -----

    pub(super) fn request_transfer(self: &Rc<Self>, moving: bool) {
        let sources = self.active_panel().selected();
        if sources.is_empty() {
            return;
        }
        let ask = match moving {
            true => self.options.borrow().confirm_move,
            false => self.options.borrow().confirm_copy,
        };
        let word = if moving { "Move" } else { "Copy" };
        let what = format::names(sources.iter().map(PathBuf::as_path));
        let title = format!("{word} {what} to {}?", self.target_name());
        self.confirm_then(ask, &title, word, move |app| {
            app.start_transfer(moving, sources.clone())
        });
    }

    pub(super) fn target_name(&self) -> String {
        ask::target_name(&self.other_panel().place())
    }

    pub(super) fn start_transfer(self: &Rc<Self>, moving: bool, sources: Vec<PathBuf>) {
        let target = self.other_panel().path();
        let (from, to) = (self.active_panel().place(), self.other_panel().place());
        if !from.is_local() || !to.is_local() {
            let what = format::names(sources.iter().map(PathBuf::as_path));
            let target = PathBuf::from(self.target_name());
            let kind = if moving { JobKind::Move } else { JobKind::Copy };
            let about = About { kind, what, sources: sources.clone(), target: Some(target) };
            return match ServerJob::copy_or_move(
                moving,
                from,
                sources,
                to,
                self.options.borrow().conflict_answer(),
            ) {
                Ok(copy) => {
                    self.note.hide();
                    self.jobs.add_job(Box::new(copy), about);
                }
                Err(e) => self.show_error("Nothing was changed", &e),
            };
        }
        let request = if moving {
            Request::Move { sources: sources.clone(), target }
        } else {
            Request::Copy { sources: sources.clone(), target }
        };
        self.plan_job(request, sources);
    }

    pub(super) fn request_trash(self: &Rc<Self>) {
        let (place, paths) = (self.active_panel().place(), self.active_panel().selected());
        if !place.is_local() {
            return self.request_server_delete(place, paths);
        }
        if !paths.is_empty() {
            let what = format::names(paths.iter().map(PathBuf::as_path));
            let (title, ask) =
                (format!("Move {what} to {TRASH}?"), self.options.borrow().confirm_trash);
            self.confirm_then(ask, &title, MOVE_TO_TRASH, move |app| {
                app.plan_job(Request::Trash(paths.clone()), paths.clone());
            });
        }
    }

    pub(super) fn request_delete(self: &Rc<Self>) {
        let (place, paths) = (self.active_panel().place(), self.active_panel().selected());
        if !place.is_local() {
            return self.request_server_delete(place, paths);
        }
        if !paths.is_empty() {
            self.plan_job(Request::Delete(paths.clone()), paths);
        }
    }

    /// Lists everything on the server, and asks before it is deleted.
    fn request_server_delete(self: &Rc<Self>, place: Place, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let app = Rc::clone(self);
        glib::spawn_future_local(async move {
            let title =
                format!("Looking into {}", format::names(paths.iter().map(PathBuf::as_path)));
            let (from, sources) = (place.clone(), paths.clone());
            match app.wait_for(&title, move || Ok(Removal::plan(&from, &sources))).await {
                Some(Ok(Ok(removal))) => app.confirm_server_delete(place, paths, removal),
                Some(Ok(Err(e))) => app.show_error("Nothing was deleted", &e),
                Some(Err(e)) => app.show_error("Nothing was deleted", &e),
                None => {}
            }
        });
    }

    fn confirm_server_delete(self: &Rc<Self>, place: Place, paths: Vec<PathBuf>, removal: Removal) {
        let what = format::names(paths.iter().map(PathBuf::as_path));
        let count = removal.item_count();
        let title = format!("Delete {what} permanently from {}?", ask::target_name(&place));
        let text = ask::describe_delete(paths.len(), count, None);
        let mut sheet = Sheet::new(&title, &format!("{} {text}", ask::NO_TRASH_ON_SERVER));
        if paths.len() > 1 {
            let word = |path| if removal.is_folder(path) { "Folder" } else { "" };
            let rows = paths.iter().map(|path| (format::name(path), word(path).into()));
            sheet.add(&build_fact_list(rows));
        }
        sheet.button(&self.sheets, "Cancel", Look::Plain, || {});
        let delete = weak_call(self, move |app| {
            let (sources, what) = (paths.clone(), what.clone());
            let about = About { kind: JobKind::Delete, what, sources, target: None };
            app.note.hide();
            let job = ServerJob::delete(place.clone(), removal.clone());
            app.jobs.add_job(Box::new(job), about);
        });
        let word = format!("Delete {}", format::items(count));
        sheet.button(&self.sheets, &word, Look::Danger, delete);
        self.sheets.show(sheet);
    }

    pub(super) fn plan_job(self: &Rc<Self>, request: Request, sources: Vec<PathBuf>) {
        let (app, engine) = (Rc::clone(self), self.engine.clone());
        let target = find_target(&request);
        glib::spawn_future_local(async move {
            match run_in_background(move || engine.plan(request)).await {
                Ok(plan) => app.follow_plan(plan, sources, target),
                Err(e) => app.show_error("Nothing was changed", &e),
            }
        });
    }

    /// Starts a plan, or asks first if it deletes or has problems.
    pub(super) fn follow_plan(
        self: &Rc<Self>,
        plan: Plan,
        sources: Vec<PathBuf>,
        target: Option<PathBuf>,
    ) {
        let what = format::names(sources.iter().map(PathBuf::as_path));
        let about = About { kind: plan.kind(), what, sources, target };
        if plan.kind() == JobKind::Delete {
            self.confirm_delete(plan, about, None);
        } else if plan.lacks_space() || !plan.problems.is_empty() {
            self.confirm_problems(plan, about);
        } else {
            let options = self.options.borrow().job_options();
            self.start_planned_job(plan, about, options);
        }
    }

    pub(super) fn confirm_delete(self: &Rc<Self>, plan: Plan, about: About, before: Option<usize>) {
        let (count, sources) = (plan.item_count(), about.sources.clone());
        let title = format!("Delete {} permanently?", about.what);
        let text = ask::describe_delete(sources.len(), count, before);
        let mut sheet = Sheet::new(&title, &text);
        if sources.len() > 1 {
            sheet.add(&build_fact_list(sources.iter().map(|path| {
                (format::name(path), if path.is_dir() { "Folder".into() } else { String::new() })
            })));
        }
        sheet.button(&self.sheets, "Cancel", Look::Plain, || {});
        let to_trash = sources.clone();
        let trash = weak_call(self, move |app| {
            app.plan_job(Request::Trash(to_trash.clone()), to_trash.clone());
        });
        sheet.button(&self.sheets, MOVE_TO_TRASH, Look::Plain, trash);
        let delete = weak_call(self, move |app| {
            let options = JobOptions { confirmed_items: Some(count), ..JobOptions::default() };
            app.start_planned_job(plan.clone(), about.clone(), options);
        });
        let word = format!("Delete {}", format::items(count));
        sheet.button(&self.sheets, &word, Look::Danger, delete);
        self.sheets.show(sheet);
    }

    pub(super) fn confirm_problems(self: &Rc<Self>, plan: Plan, about: About) {
        let (title, text) = ask::describe_problems(&plan);
        let mut sheet = Sheet::new(&title, &text);
        if !plan.problems.is_empty() {
            sheet.add(&build_fact_list(ask::problem_rows(&plan)));
        }
        sheet.button(&self.sheets, "Cancel", Look::Plain, || {});
        let start = weak_call(self, move |app| {
            let options = app.options.borrow().job_options();
            app.start_planned_job(plan.clone(), about.clone(), options);
        });
        sheet.button(&self.sheets, "Start anyway", Look::Main, start);
        self.sheets.show(sheet);
    }

    pub(super) fn start_planned_job(
        self: &Rc<Self>,
        plan: Plan,
        about: About,
        options: JobOptions,
    ) {
        let engine = self.engine.clone();
        self.start_job(about, move || engine.start(plan, options));
    }

    pub(super) fn start_job(
        self: &Rc<Self>,
        about: About,
        start: impl FnOnce() -> Result<Job, Error> + Send + 'static,
    ) {
        let app = Rc::clone(self);
        glib::spawn_future_local(async move {
            match run_in_background(start).await {
                Ok(job) => {
                    app.note.hide();
                    app.jobs.add_job(Box::new(job), about);
                }
                Err(e) => app.show_error("The job did not start", &e),
            }
        });
    }

    pub(super) fn handle_job_end(self: &Rc<Self>, about: &About, report: &Report, id: Option<i64>) {
        match about.new_names(report) {
            Some((folder, names)) => self.show_renamed(&folder, names),
            None => self.panels.iter().for_each(|panel| panel.refresh()),
        }
        if self.closing.get() {
            return;
        }
        if let Outcome::Stopped(error) = &report.outcome {
            if let Error::ConfirmationOutdated { confirmed, .. } = error {
                self.confirm_changed_delete(about.clone(), *confirmed);
                return;
            }
            self.show_error("The job stopped", error);
            self.recover_jobs();
            return;
        }
        if let Some(path) = about.new_path().filter(|_| report.done() > 0) {
            self.active_panel().show_item(&Place::local(path));
        }
        let undo = id.filter(|_| about.kind.can_undo() && report.done() > 0);
        self.show_note(
            &format::describe_ended_job(about.kind, &about.what, about.target.as_deref(), report),
            undo,
        );
    }

    pub(super) fn confirm_changed_delete(self: &Rc<Self>, about: About, before: usize) {
        let (app, engine, paths) = (Rc::clone(self), self.engine.clone(), about.sources.clone());
        glib::spawn_future_local(async move {
            match run_in_background(move || engine.plan(Request::Delete(paths))).await {
                Ok(plan) => app.confirm_delete(plan, about, Some(before)),
                Err(e) => app.show_error("Nothing was deleted", &e),
            }
        });
    }

    // ----- Undo and history -----

    pub(super) fn undo_last_job(self: &Rc<Self>) {
        let (app, engine) = (Rc::clone(self), self.engine.clone());
        glib::spawn_future_local(async move {
            match run_in_background(move || engine.history(100)).await {
                Ok(jobs) => match jobs.iter().find(|job| job.can_undo) {
                    Some(job) => app.undo_job(job.id),
                    None => app.show_note("There is nothing to undo.", None),
                },
                Err(e) => app.show_error("The history cannot be read", &e),
            }
        });
    }

    pub(super) fn undo_job(self: &Rc<Self>, id: i64) {
        let engine = self.engine.clone();
        let about = About::earlier_job(JobKind::Undo, String::new());
        self.start_job(about, move || engine.undo(id));
    }

    pub(super) fn show_history(self: &Rc<Self>) {
        let (app, engine) = (Rc::clone(self), self.engine.clone());
        glib::spawn_future_local(async move {
            let jobs = match run_in_background(move || engine.history(100)).await {
                Ok(jobs) => jobs,
                Err(e) => return app.show_error("The history cannot be read", &e),
            };
            let text = ask::history_text(jobs.is_empty());
            let mut sheet = Sheet::new("History", text);
            let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
            for job in jobs {
                let (title, remark) = ask::describe_job(&job);
                let words = gtk::Box::new(gtk::Orientation::Vertical, 2);
                words.set_hexpand(true);
                let title = gtk::Label::builder().label(&title).xalign(0.0).max_width_chars(44);
                words.append(&title.ellipsize(gtk::pango::EllipsizeMode::Middle).build());
                let remark = gtk::Label::builder().label(&remark).xalign(0.0);
                words.append(&remark.css_classes(["quiet"]).build());
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 24);
                row.add_css_class("fact-row");
                // So the arrow keys and Tab can scroll the list.
                row.set_focusable(true);
                row.append(&words);
                if job.can_undo {
                    let button = gtk::Button::builder().label("Undo").valign(gtk::Align::Center);
                    let button = button.build();
                    let undo = weak_call(&app, move |app| {
                        app.sheets.close();
                        app.undo_job(job.id);
                    });
                    button.connect_clicked(move |_| undo());
                    row.append(&button);
                }
                list.append(&row);
            }
            let scroll = gtk::ScrolledWindow::builder()
                .child(&list)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .propagate_natural_height(true)
                .max_content_height(360)
                .css_classes(["facts"])
                .build();
            sheet.add(&scroll);
            sheet.button(&app.sheets, "Close", Look::Main, || {});
            app.sheets.show(sheet);
        });
    }

    // ----- Recovery -----

    pub(super) fn recover_jobs(self: &Rc<Self>) {
        let (app, engine) = (Rc::clone(self), self.engine.clone());
        glib::spawn_future_local(async move {
            match run_in_background(move || engine.recover()).await {
                Ok(jobs) => jobs.into_iter().for_each(|job| app.offer_to_continue(&job)),
                Err(e) => app.show_error("Interrupted jobs cannot be checked", &e),
            }
        });
    }

    pub(super) fn offer_to_continue(self: &Rc<Self>, job: &Interrupted) {
        let (title, text) = ask::describe_interrupted(job);
        let mut sheet = Sheet::new(&title, &text);
        let (id, kind) = (job.id, job.kind);
        let keep = weak_call(self, move |app| {
            let (app, engine) = (Rc::clone(app), app.engine.clone());
            glib::spawn_future_local(async move {
                match run_in_background(move || engine.dismiss(id)).await {
                    Ok(()) => {
                        app.show_note("Everything stays as it is.", kind.can_undo().then_some(id))
                    }
                    Err(e) => app.show_error("The job cannot be closed", &e),
                }
            });
        });
        // Escape must decide nothing, so the offer comes again at the next start.
        sheet.button(&self.sheets, "Decide later", Look::Plain, || {});
        sheet.button(&self.sheets, "Leave as it is", Look::Plain, keep);
        let what = format::items(job.finished + job.remaining);
        let resume = weak_call(self, move |app| {
            let engine = app.engine.clone();
            let about = About::earlier_job(kind, what.clone());
            let options = app.options.borrow().job_options();
            app.start_job(about, move || engine.resume(id, options));
        });
        sheet.button(&self.sheets, "Continue", Look::Main, resume);
        self.sheets.show(sheet);
    }
}
