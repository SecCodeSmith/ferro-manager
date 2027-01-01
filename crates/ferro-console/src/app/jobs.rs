//! File jobs: starting, following, undoing and recovering them.

use std::path::PathBuf;
use std::time::Instant;

use ferro_common::ask::{self, Look, MOVE_TO_TRASH, Reply, TRASH};
use ferro_common::format;
use ferro_common::work::{About, Meter, RunningJob, ServerJob, find_target};
use ferro_core::{
    Error, Event, Interrupted, Job, JobKind, Options as JobOptions, Outcome, Phase, Plan, Question,
    Report, Request,
};

use ferro_remote::{Place, Removal};

use super::{App, Running};
use crate::dialog::Dialog;
use crate::panel::Panel;

fn names(paths: &[PathBuf]) -> String {
    format::names(paths.iter().map(PathBuf::as_path))
}

impl App {
    pub(super) fn request_transfer(&mut self, moving: bool) {
        let sources = self.active_panel().selected();
        if sources.is_empty() {
            return;
        }
        let (ask, word) = match moving {
            true => (self.options.confirm_move, "Move"),
            false => (self.options.confirm_copy, "Copy"),
        };
        let target = ask::target_name(&self.other_panel().place);
        let title = format!("{word} {} to {target}?", names(&sources));
        self.confirm_then(ask, &title, word, move |app| {
            app.start_transfer(moving, sources.clone())
        });
    }

    fn start_transfer(&mut self, moving: bool, sources: Vec<PathBuf>) {
        let (from, to) = (self.active_panel().place.clone(), self.other_panel().place.clone());
        if from.is_local() && to.is_local() {
            let request = match moving {
                true => Request::Move { sources: sources.clone(), target: to.path },
                false => Request::Copy { sources: sources.clone(), target: to.path },
            };
            return self.plan_job(request, sources);
        }
        let about = About {
            kind: if moving { JobKind::Move } else { JobKind::Copy },
            what: names(&sources),
            sources: sources.clone(),
            target: Some(PathBuf::from(ask::target_name(&to))),
        };
        match ServerJob::copy_or_move(moving, from, sources, to, self.options.conflict_answer()) {
            Ok(copy) => {
                self.active_panel().picked.clear();
                self.add_running_job(Box::new(copy), about);
            }
            Err(e) => self.show_error("Nothing was changed", &e),
        }
    }

    pub(super) fn request_trash(&mut self) {
        let (place, paths) = (self.active_panel().place.clone(), self.active_panel().selected());
        if !place.is_local() {
            return self.request_server_delete(place, paths);
        }
        if !paths.is_empty() {
            let title = format!("Move {} to {TRASH}?", names(&paths));
            let ask = self.options.confirm_trash;
            self.confirm_then(ask, &title, MOVE_TO_TRASH, move |app| {
                app.plan_job(Request::Trash(paths.clone()), paths.clone());
            });
        }
    }

    pub(super) fn request_delete(&mut self) {
        let (place, paths) = (self.active_panel().place.clone(), self.active_panel().selected());
        if !place.is_local() {
            return self.request_server_delete(place, paths);
        }
        if !paths.is_empty() {
            self.plan_job(Request::Delete(paths.clone()), paths);
        }
    }

    /// Lists everything on the server, and asks before it is deleted.
    fn request_server_delete(&mut self, place: Place, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let (from, sources) = (place.clone(), paths.clone());
        self.wait_for(
            &format!("Looking into {}", names(&paths)),
            move || Removal::plan(&from, &sources),
            move |app, removal| match removal {
                Ok(removal) => app.confirm_server_delete(place, paths, removal),
                Err(e) => app.show_error("Nothing was deleted", &e),
            },
        );
    }

    fn confirm_server_delete(&mut self, place: Place, paths: Vec<PathBuf>, removal: Removal) {
        let (what, count) = (names(&paths), removal.item_count());
        let title = format!("Delete {what} permanently from {}?", ask::target_name(&place));
        let text = ask::describe_delete(paths.len(), count, None);
        let mut dialog = Dialog::new(&title, &format!("{} {text}", ask::NO_TRASH_ON_SERVER));
        if paths.len() > 1 {
            let word = |path| if removal.is_folder(path) { "Folder" } else { "" };
            dialog = dialog.facts(paths.iter().map(|path| (format::name(path), word(path).into())));
        }
        let word = format!("Delete {}", format::items(count));
        let dialog = dialog.close("Cancel", Look::Plain).button(&word, Look::Danger, {
            move |app, _| {
                let (sources, what) = (paths.clone(), what.clone());
                let about = About { kind: JobKind::Delete, what, sources, target: None };
                app.active_panel().picked.clear();
                let job = ServerJob::delete(place.clone(), removal.clone());
                app.add_running_job(Box::new(job), about);
            }
        });
        self.show_dialog(dialog.start_safe());
    }

    pub(super) fn plan_job(&mut self, request: Request, sources: Vec<PathBuf>) {
        let engine = self.engine.clone();
        let target = find_target(&request);
        self.run_in_background(
            move || engine.plan(request),
            move |app, plan| match plan {
                Ok(plan) => app.follow_plan(plan, sources, target),
                Err(e) => app.show_error("Nothing was changed", &e),
            },
        );
    }

    /// Starts a plan, or asks first if it deletes or has problems.
    pub(super) fn follow_plan(
        &mut self,
        plan: Plan,
        sources: Vec<PathBuf>,
        target: Option<PathBuf>,
    ) {
        let about = About { kind: plan.kind(), what: names(&sources), sources, target };
        if plan.kind() == JobKind::Delete {
            self.confirm_delete(plan, about, None);
        } else if plan.lacks_space() || !plan.problems.is_empty() {
            self.confirm_problems(plan, about);
        } else {
            let options = self.options.job_options();
            self.start_planned_job(plan, about, options);
        }
    }

    fn confirm_delete(&mut self, plan: Plan, about: About, before: Option<usize>) {
        let (count, sources) = (plan.item_count(), about.sources.clone());
        let title = format!("Delete {} permanently?", about.what);
        let mut dialog = Dialog::new(&title, &ask::describe_delete(sources.len(), count, before));
        if sources.len() > 1 {
            dialog = dialog.facts(sources.iter().map(|path| {
                (format::name(path), if path.is_dir() { "Folder".into() } else { String::new() })
            }));
        }
        let word = format!("Delete {}", format::items(count));
        let dialog = dialog
            .close("Cancel", Look::Plain)
            .button(MOVE_TO_TRASH, Look::Plain, move |app, _| {
                app.plan_job(Request::Trash(sources.clone()), sources.clone());
            })
            .button(&word, Look::Danger, move |app, _| {
                let options = JobOptions { confirmed_items: Some(count), ..JobOptions::default() };
                app.start_planned_job(plan.clone(), about.clone(), options);
            });
        self.show_dialog(dialog.start_safe());
    }

    fn confirm_problems(&mut self, plan: Plan, about: About) {
        let (title, text) = ask::describe_problems(&plan);
        let dialog = Dialog::new(&title, &text)
            .facts(ask::problem_rows(&plan))
            .close("Cancel", Look::Plain)
            .button("Start anyway", Look::Main, move |app, _| {
                let options = app.options.job_options();
                app.start_planned_job(plan.clone(), about.clone(), options);
            });
        self.show_dialog(dialog.start_main());
    }

    fn start_planned_job(&mut self, plan: Plan, about: About, options: JobOptions) {
        let engine = self.engine.clone();
        // The job has its own list of items now.
        self.active_panel().picked.clear();
        self.start_job(about, move || engine.start(plan, options));
    }

    fn start_job(
        &mut self,
        about: About,
        start: impl FnOnce() -> Result<Job, Error> + Send + 'static,
    ) {
        self.run_in_background(start, move |app, job| match job {
            Ok(job) => app.add_running_job(Box::new(job), about),
            Err(e) => app.show_error("The job did not start", &e),
        });
    }

    // ----- Running jobs -----

    fn add_running_job(&mut self, job: Box<dyn RunningJob>, about: About) {
        self.note = None;
        if self.closing {
            // The person decided to close while the job was being prepared.
            job.cancel();
        }
        self.jobs.push(Running { job, about, meter: Meter::default(), started: Instant::now() });
    }

    pub(super) fn handle_job_events(&mut self) {
        let mut index = 0;
        while index < self.jobs.len() {
            match self.jobs[index].job.try_event() {
                Some(Event::Question(question)) => self.show_question(index, &question),
                Some(Event::Ended) => {
                    let running = self.jobs.remove(index);
                    self.handle_job_end(&running);
                }
                None => index += 1,
            }
        }
    }

    fn show_question(&mut self, index: usize, question: &Question) {
        let running = &self.jobs[index];
        let ask = ask::describe_question(&*running.job, question);
        let number = running.started;
        let mut dialog = Dialog::new(&ask.title, &ask.text);
        let all = ask.sides.len().min(1);
        dialog = dialog.facts(
            ask.sides
                .into_iter()
                .map(|[role, size, time, place]| (role, format!("{size}  ·  {time}  ·  {place}"))),
        );
        if let Some(name) = ask.all {
            dialog = dialog.check(name, false);
        }
        for (name, look, reply) in ask.buttons {
            dialog = dialog.button(name, look, move |app, dialog| {
                let job = app.jobs.iter().find(|running| running.started == number);
                match (job, reply) {
                    (Some(running), Reply::Answer(answer)) => {
                        running.job.answer(answer, dialog.is_on(all));
                    }
                    (Some(running), Reply::CancelJob) => running.job.cancel(),
                    (None, _) => {}
                }
            });
        }
        if self.closing {
            return self.jobs[index].job.cancel();
        }
        self.queue_dialog(dialog.start_main());
    }

    fn handle_job_end(&mut self, running: &Running) {
        let renamed = running.job.report().and_then(|report| running.about.new_names(&report));
        match renamed {
            Some((folder, names)) => self.show_renamed(&folder, names),
            None => self.panels.iter_mut().for_each(Panel::refresh),
        }
        let (about, id) = (&running.about, running.job.undo_id());
        let Some(report) = running.job.report().filter(|_| !self.closing) else { return };
        if let Outcome::Stopped(error) = &report.outcome {
            if let Error::ConfirmationOutdated { confirmed, .. } = error {
                return self.confirm_changed_delete(about.clone(), *confirmed);
            }
            self.show_error("The job stopped", error);
            return self.recover_jobs();
        }
        if let Some(path) = about.new_path().filter(|_| report.done() > 0) {
            self.active_panel().show_item(&Place::local(path));
        }
        let undo = id.is_some() && about.kind.can_undo() && report.done() > 0;
        let text =
            format::describe_ended_job(about.kind, &about.what, about.target.as_deref(), &report);
        let key = self.bindings.first_key("undo").filter(|_| undo);
        let hint = key.map(|key| format!(" {key} undoes it.")).unwrap_or_default();
        self.show_note(&format!("{text}{hint}"));
        if report.failed() > 0 {
            self.show_failures(&report);
        }
    }

    fn show_failures(&mut self, report: &Report) {
        let (title, text) = ask::describe_failures(report.failed());
        let dialog = Dialog::new(&title, text).facts(ask::failure_rows(report));
        self.queue_dialog(dialog.close("Close", Look::Main).start_main());
    }

    fn confirm_changed_delete(&mut self, about: About, before: usize) {
        let (engine, paths) = (self.engine.clone(), about.sources.clone());
        self.run_in_background(
            move || engine.plan(Request::Delete(paths)),
            move |app, plan| match plan {
                Ok(plan) => app.confirm_delete(plan, about, Some(before)),
                Err(e) => app.show_error("Nothing was deleted", &e),
            },
        );
    }

    pub(super) fn show_jobs(&mut self) {
        let row = |running: &Running| {
            let about = &running.about;
            let title =
                format::describe_running_job(about.kind, &about.what, about.target.as_deref());
            let mut meter = running.meter;
            (title, meter.measure(&running.job.progress()).1)
        };
        let rows: Vec<_> = self.jobs.iter().map(row).collect();
        let numbers: Vec<Instant> = self.jobs.iter().map(|running| running.started).collect();
        let text = if rows.is_empty() { "Nothing is running." } else { "" };
        let mut dialog = Dialog::new("Running jobs", text).list(rows, 0);
        dialog = dialog.close("Close", Look::Plain);
        if !numbers.is_empty() {
            let paused = self.jobs.iter().any(|r| r.job.progress().phase == Phase::Paused);
            let word = if paused { "Pause or continue" } else { "Pause" };
            for (word, look, cancel) in
                [("Cancel job", Look::Plain, true), (word, Look::Main, false)]
            {
                let numbers = numbers.clone();
                dialog = dialog.button(word, look, move |app, dialog| {
                    let number = numbers[dialog.chosen(0)];
                    match app.jobs.iter().find(|running| running.started == number) {
                        Some(running) if cancel => running.job.cancel(),
                        Some(running) => running.job.toggle_pause(),
                        None => app.show_note("The job has ended."),
                    }
                });
            }
        }
        self.show_dialog(dialog.start());
    }

    // ----- Undo, history and recovery -----

    pub(super) fn undo_last_job(&mut self) {
        let engine = self.engine.clone();
        self.run_in_background(
            move || engine.history(100),
            |app, jobs| match jobs {
                Ok(jobs) => match jobs.iter().find(|job| job.can_undo) {
                    Some(job) => app.undo_job(job.id),
                    None => app.show_note("There is nothing to undo."),
                },
                Err(e) => app.show_error("The history cannot be read", &e),
            },
        );
    }

    fn undo_job(&mut self, id: i64) {
        let engine = self.engine.clone();
        let about = About::earlier_job(JobKind::Undo, String::new());
        self.start_job(about, move || engine.undo(id));
    }

    pub(super) fn show_history(&mut self) {
        let engine = self.engine.clone();
        self.run_in_background(
            move || engine.history(100),
            |app, jobs| {
                let jobs = match jobs {
                    Ok(jobs) => jobs,
                    Err(e) => return app.show_error("The history cannot be read", &e),
                };
                let undo: Vec<_> = jobs.iter().map(|job| job.can_undo.then_some(job.id)).collect();
                let any = undo.iter().any(Option::is_some);
                let mut dialog = Dialog::new("History", ask::history_text(jobs.is_empty()))
                    .list(jobs.iter().map(ask::describe_job).collect(), 0)
                    .close("Close", Look::Plain);
                if any {
                    dialog = dialog.button("Undo", Look::Main, move |app, dialog| {
                        match undo[dialog.chosen(0)] {
                            Some(id) => app.undo_job(id),
                            None => app.show_form_again(dialog, "This job cannot be undone."),
                        }
                    });
                }
                app.show_dialog(dialog.start());
            },
        );
    }

    pub(super) fn recover_jobs(&mut self) {
        let engine = self.engine.clone();
        self.run_in_background(
            move || engine.recover(),
            |app, jobs| match jobs {
                Ok(jobs) => jobs.iter().for_each(|job| app.offer_to_continue(job)),
                Err(e) => app.show_error("Interrupted jobs cannot be checked", &e),
            },
        );
    }

    fn offer_to_continue(&mut self, job: &Interrupted) {
        let (title, text) = ask::describe_interrupted(job);
        let (id, kind) = (job.id, job.kind);
        let what = format::items(job.finished + job.remaining);
        // Escape must decide nothing, so the offer comes again at the next start.
        let dialog = Dialog::new(&title, &text)
            .close("Decide later", Look::Plain)
            .button("Leave as it is", Look::Plain, move |app, _| {
                let engine = app.engine.clone();
                app.run_in_background(
                    move || engine.dismiss(id),
                    |app, done| match done {
                        Ok(()) => app.show_note("Everything stays as it is."),
                        Err(e) => app.show_error("The job cannot be closed", &e),
                    },
                );
            })
            .button("Continue", Look::Main, move |app, _| {
                let (engine, options) = (app.engine.clone(), app.options.job_options());
                let about = About::earlier_job(kind, what.clone());
                app.start_job(about, move || engine.resume(id, options));
            });
        self.queue_dialog(dialog.start_main());
    }
}
