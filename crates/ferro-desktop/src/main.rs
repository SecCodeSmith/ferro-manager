//! Ferro, a light two-panel file manager.
//!
//! `ferro [LEFT FOLDER] [RIGHT FOLDER]`

// Without this, Windows opens a terminal next to the window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod jobs;
mod note;
mod panel;
mod sheet;
mod system;
mod window;

use std::path::PathBuf;

use ferro_common::{ask, format, list, options, shell, trail};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};

fn main() -> glib::ExitCode {
    let asks = |text: std::ffi::OsString| {
        ["--version", "-V", "--help", "-h"].iter().any(|known| text == *known)
    };
    // GTK is not needed for this, so it works without a screen too.
    if std::env::args_os().skip(1).any(asks) {
        system::print(&ferro_common::about::usage("ferro"));
        return glib::ExitCode::SUCCESS;
    }
    let app = gtk::Application::builder()
        .application_id("io.github.seccodesmith.Ferro")
        .flags(gio::ApplicationFlags::HANDLES_OPEN | gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_startup(|_| {
        let (Some(display), Some(settings)) = (gdk::Display::default(), gtk::Settings::default())
        else {
            return;
        };
        let style = gtk::CssProvider::new();
        let paint = move |settings: &gtk::Settings| {
            let dark = settings.is_gtk_application_prefer_dark_theme();
            let colours = if dark { include_str!("dark.css") } else { include_str!("light.css") };
            style.load_from_string(&format!("{colours}\n{}", include_str!("style.css")));
            let priority = gtk::STYLE_PROVIDER_PRIORITY_APPLICATION;
            gtk::style_context_add_provider_for_display(&display, &style, priority);
        };
        paint(&settings);
        settings.connect_gtk_application_prefer_dark_theme_notify(paint);
    });
    app.connect_activate(|app| window::open(app, &[]));
    app.connect_open(|app, files, _| {
        let paths: Vec<PathBuf> = files.iter().filter_map(FileExt::path).collect();
        window::open(app, &paths);
    });
    app.run()
}
