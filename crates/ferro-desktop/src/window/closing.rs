//! Closing the window without losing work.

use super::*;

impl App {
    pub(super) fn is_busy(&self) -> bool {
        self.jobs.count() > 0 || self.command.is_running() || self.is_working()
    }

    fn is_working(&self) -> bool {
        !self.work.borrow().is_empty()
    }

    /// Stops everything and closes the window when it has ended.
    fn stop_and_close(self: &Rc<Self>) {
        self.closing.set(true);
        self.jobs.cancel_all();
        self.command.kill();
        self.work.borrow().iter().for_each(|(watch, _)| watch.stop());
        let weak = Rc::downgrade(self);
        // Jobs clean up first. Other work can hang on a dead network, so it gets less time.
        let limit = Instant::now() + Duration::from_secs(3);
        glib::timeout_add_local(Duration::from_millis(50), move || match weak.upgrade() {
            Some(app) if app.jobs.count() > 0 || (app.is_working() && Instant::now() < limit) => {
                glib::ControlFlow::Continue
            }
            Some(app) => {
                app.window.close();
                glib::ControlFlow::Break
            }
            None => glib::ControlFlow::Break,
        });
    }

    pub(super) fn handle_close(self: &Rc<Self>) -> glib::Propagation {
        if !self.closing.get() && !self.leaves_files.get() && self.has_open_files() {
            self.ask_about_open_files();
            return glib::Propagation::Stop;
        }
        if !self.closing.get() && !self.is_busy() && self.options.borrow().confirm_exit {
            let mut sheet = Sheet::new("Close Ferro?", "");
            sheet.button(&self.sheets, "Cancel", Look::Plain, || {});
            let close = weak_call(self, |app| {
                app.closing.set(true);
                app.window.close();
            });
            sheet.button(&self.sheets, "Close", Look::Main, close);
            // One question is enough, even if the window is closed again.
            if !self.sheets.is_open() {
                self.sheets.show(sheet);
            }
            return glib::Propagation::Stop;
        }
        if self.closing.get() || !self.is_busy() {
            let places = self.panels.each_ref().map(|panel| panel.place());
            self.edited.borrow_mut().clear();
            self.sharing.close();
            self.options.borrow_mut().save_folders(places, &self.options_file);
            return glib::Propagation::Proceed;
        }
        // A question would wait behind the window of the work.
        let work = self.work.borrow();
        if let Some((_, hint)) = work.iter().find(|(_, hint)| hint.root().is_some()) {
            hint.set_visible(true);
            return glib::Propagation::Stop;
        }
        drop(work);
        if self.jobs.count() == 0 && self.is_working() {
            let text = "If you close Ferro now, it stops in the middle.";
            let mut sheet = Sheet::new("Ferro is still working", text);
            sheet.button(&self.sheets, "Keep open", Look::Main, || {});
            let stop = weak_call(self, App::stop_and_close);
            sheet.button(&self.sheets, "Stop and close", Look::Plain, stop);
            self.sheets.show(sheet);
            return glib::Propagation::Stop;
        }
        if self.jobs.count() == 0 {
            let text = "If you close Ferro now, the command is stopped.";
            let mut sheet = Sheet::new("A command is still running", text);
            sheet.button(&self.sheets, "Keep open", Look::Main, || {});
            let stop = weak_call(self, |app| {
                app.command.kill();
                app.closing.set(true);
                app.window.close();
            });
            sheet.button(&self.sheets, "Stop and close", Look::Plain, stop);
            if !self.sheets.is_open() {
                self.sheets.show(sheet);
            }
            return glib::Propagation::Stop;
        }
        let mut sheet = Sheet::new("A job is still running", ask::STILL_RUNNING);
        sheet.button(&self.sheets, "Keep open", Look::Main, || {});
        let cancel = weak_call(self, App::stop_and_close);
        sheet.button(&self.sheets, "Cancel job and close", Look::Plain, cancel);
        self.sheets.show(sheet);
        glib::Propagation::Stop
    }
}
