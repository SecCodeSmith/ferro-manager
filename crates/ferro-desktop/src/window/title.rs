//! The buttons of the window itself.
//!
//! Ferro draws them, because the themes of some desktops, such as KDE Plasma, hide the ones of GTK.

use std::f64::consts::{FRAC_PI_2, PI};

use gtk::cairo::{Context, Error};
use gtk::prelude::*;

const SIZE: i32 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    Minimize,
    Maximize,
    Restore,
    Close,
    Moon,
}

impl Sign {
    /// Draws on a field of 16 by 16.
    fn draw(self, context: &Context) -> Result<(), Error> {
        context.set_line_width(1.5);
        match self {
            Self::Minimize => {
                context.move_to(3.0, 11.0);
                context.line_to(13.0, 11.0);
            }
            Self::Maximize => context.rectangle(3.5, 3.5, 9.0, 9.0),
            Self::Restore => {
                context.rectangle(3.0, 6.0, 7.0, 7.0);
                context.move_to(6.0, 3.0);
                context.line_to(13.0, 3.0);
                context.line_to(13.0, 10.0);
            }
            Self::Close => {
                context.move_to(3.5, 3.5);
                context.line_to(12.5, 12.5);
                context.move_to(12.5, 3.5);
                context.line_to(3.5, 12.5);
            }
            Self::Moon => {
                context.arc(8.0, 8.0, 5.5, -FRAC_PI_2, PI);
                context.arc_negative(5.5, 5.5, 3.6, 2.4, -0.8);
                context.close_path();
            }
        }
        context.stroke()
    }

    /// A picture in the colour of the text around it.
    pub fn build(self) -> gtk::DrawingArea {
        let area = gtk::DrawingArea::builder().content_width(SIZE).content_height(SIZE).build();
        area.set_valign(gtk::Align::Center);
        area.set_halign(gtk::Align::Center);
        area.set_draw_func(move |area, context, _, _| {
            let colour = area.color();
            context.set_source_rgba(
                colour.red().into(),
                colour.green().into(),
                colour.blue().into(),
                colour.alpha().into(),
            );
            // A picture that fails leaves the hint of the button.
            let _ = self.draw(context);
        });
        area
    }
}

fn build_button(sign: Sign, tip: &str) -> gtk::Button {
    let button = gtk::Button::builder().child(&sign.build()).tooltip_text(tip).focusable(false);
    let button = button.css_classes(["window-button"]).build();
    button.update_property(&[gtk::accessible::Property::Label(tip)]);
    button
}

/// Whether the desktop has the button for closing on the left.
fn is_left(layout: &str) -> bool {
    layout.split(':').next().is_some_and(|left| left.contains("close"))
}

/// Puts the buttons for the window into its bar.
pub fn add_window_buttons(bar: &gtk::HeaderBar, window: &gtk::ApplicationWindow) {
    bar.set_show_title_buttons(false);
    let minimize = build_button(Sign::Minimize, "Minimize");
    let size = build_button(Sign::Maximize, "Maximize");
    let close = build_button(Sign::Close, "Close");
    close.add_css_class("close");
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    let layout = gtk::Settings::default().and_then(|settings| settings.gtk_decoration_layout());
    if layout.is_some_and(|layout| is_left(&layout)) {
        [&close, &minimize, &size].into_iter().for_each(|button| row.append(button));
        bar.pack_start(&row);
    } else {
        [&minimize, &size, &close].into_iter().for_each(|button| row.append(button));
        bar.pack_end(&row);
    }

    let of = window.clone();
    minimize.connect_clicked(move |_| of.minimize());
    let of = window.clone();
    size.connect_clicked(move |_| of.set_maximized(!of.is_maximized()));
    let of = window.clone();
    close.connect_clicked(move |_| of.close());
    window.connect_maximized_notify(move |window| {
        let (sign, tip) = match window.is_maximized() {
            true => (Sign::Restore, "Restore"),
            false => (Sign::Maximize, "Maximize"),
        };
        size.set_child(Some(&sign.build()));
        size.set_tooltip_text(Some(tip));
        size.update_property(&[gtk::accessible::Property::Label(tip)]);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Scenario: Buttons of the window
    #[test]
    fn sides() {
        assert!(is_left("close,minimize,maximize:"));
        for right in ["icon:minimize,maximize,close", "menu:close", "", ":"] {
            assert!(!is_left(right), "{right}");
        }
    }
}
