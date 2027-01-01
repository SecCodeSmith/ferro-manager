//! Ferro, a light two-panel file manager.
//!
//! `ferro --help` shows the arguments.

// Without this, Windows opens a terminal next to the window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod colours;
mod jobs;
mod note;
mod panel;
mod sheet;
mod slow;
mod system;
mod window;

use ferro_common::arguments::{self, Request};
use ferro_common::{ask, format, list, options, shell, trail};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};

fn main() -> glib::ExitCode {
    // GTK is not needed for the texts, so they work without a screen too.
    let opening = match arguments::read("ferro", std::env::args_os().skip(1)) {
        Ok(Request::Open(opening)) => opening,
        Ok(Request::Print(text)) => {
            system::print(&text);
            return glib::ExitCode::SUCCESS;
        }
        Ok(Request::WriteExtension) => {
            system::write(&ferro_bridge::build_extension());
            return glib::ExitCode::SUCCESS;
        }
        Err(problem) => {
            system::print_error(&problem);
            return glib::ExitCode::from(2);
        }
    };
    let app = gtk::Application::builder()
        .application_id("io.github.seccodesmith.Ferro")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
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
    app.connect_activate(move |app| window::open(app, &opening));
    // GTK gets no arguments, because Ferro has read them. On Windows it takes its name from them.
    glib::set_prgname(Some("ferro"));
    app.run_with_args(&["ferro"])
}
