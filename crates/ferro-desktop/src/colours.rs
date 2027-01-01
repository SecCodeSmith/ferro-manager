//! Whether the system is dark, now and when the person changes it.

/// Calls `tell` at once and after every change, as long as the returned value is kept.
pub fn follow_system(window: &gtk::ApplicationWindow, tell: impl Fn(bool) + 'static) -> Follower {
    // Before Ferro chooses its own colours, GTK has the ones from its settings file.
    let usual = gtk::Settings::default().is_some_and(|settings| {
        let theme = settings.gtk_theme_name().unwrap_or_default().to_lowercase();
        settings.is_gtk_application_prefer_dark_theme() || theme.ends_with("dark")
    });
    // Themes such as Breeze on KDE colour texts for their own surfaces, not for the ones of Ferro.
    if let Some(settings) = gtk::Settings::default() {
        settings.set_gtk_theme_name(Some("Default"));
    }
    system::follow(window, move |dark| tell(dark.unwrap_or(usual)))
}

pub use system::Follower;

#[cfg(unix)]
mod system {
    use std::rc::Rc;

    use gtk::prelude::*;
    use gtk::{gio, glib};

    /// Every desktop answers here, also to programs of other desktops.
    const PORTAL: &str = "org.freedesktop.portal.Desktop";
    const PATH: &str = "/org/freedesktop/portal/desktop";
    const SETTINGS: &str = "org.freedesktop.portal.Settings";
    const GROUP: &str = "org.freedesktop.appearance";
    const KEY: &str = "color-scheme";
    /// The window waits this long, so that it does not appear in the wrong colours first.
    const PATIENCE: i32 = 250;

    pub type Follower = Option<gio::SignalSubscription>;

    pub fn follow(_: &gtk::ApplicationWindow, tell: impl Fn(Option<bool>) + 'static) -> Follower {
        let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
            tell(None);
            return None;
        };
        let tell = Rc::new(tell);
        let question = (GROUP, KEY).to_variant();
        let none = gio::DBusCallFlags::NONE;
        let answer = bus.call_sync(
            Some(PORTAL),
            PATH,
            SETTINGS,
            "Read",
            Some(&question),
            None,
            none,
            PATIENCE,
            gio::Cancellable::NONE,
        );
        tell(answer.as_ref().ok().and_then(|answer| read_scheme(&answer.child_value(0))));
        if answer.is_err_and(|e| e.matches(gio::IOErrorEnum::TimedOut)) {
            // The portal is still starting.
            let (bus, tell) = (bus.clone(), Rc::clone(&tell));
            glib::spawn_future_local(async move {
                let call = bus.call_future(
                    Some(PORTAL),
                    PATH,
                    SETTINGS,
                    "Read",
                    Some(&question),
                    None,
                    none,
                    -1,
                );
                if let Ok(answer) = call.await {
                    tell(read_scheme(&answer.child_value(0)));
                }
            });
        }
        let changed = move |signal: gio::DBusSignalRef<'_>| {
            let words = signal.parameters;
            if words.n_children() == 3 && words.child_value(1).str() == Some(KEY) {
                tell(read_scheme(&words.child_value(2)));
            }
        };
        let flags = gio::DBusSignalFlags::NONE;
        Some(bus.subscribe_to_signal(
            Some(PORTAL),
            Some(SETTINGS),
            Some("SettingChanged"),
            Some(PATH),
            Some(GROUP),
            flags,
            changed,
        ))
    }

    /// 1 is dark and 2 is light. With 0 the person chose nothing.
    fn read_scheme(value: &glib::Variant) -> Option<bool> {
        // Old portals put the value into two boxes.
        match value.as_variant() {
            Some(inner) => read_scheme(&inner),
            None => match value.get::<u32>()? {
                1 => Some(true),
                2 => Some(false),
                _ => None,
            },
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Scenario: The system is dark
        #[test]
        fn schemes() {
            let boxed = |value: u32| value.to_variant().to_variant().to_variant();
            assert_eq!(read_scheme(&boxed(1)), Some(true));
            assert_eq!(read_scheme(&2u32.to_variant()), Some(false));
            assert_eq!(read_scheme(&boxed(0)), None);
            assert_eq!(read_scheme(&"dark".to_variant()), None);
        }
    }
}

#[cfg(windows)]
mod system {
    use gtk::prelude::*;

    /// Nothing to keep: the window itself looks.
    pub struct Follower;

    /// A person changes the colours in another window, so Ferro looks when it gets active again.
    pub fn follow(
        window: &gtk::ApplicationWindow,
        tell: impl Fn(Option<bool>) + 'static,
    ) -> Follower {
        tell(ferro_common::read_system_dark());
        window.connect_is_active_notify(move |window| {
            if window.is_active() {
                tell(ferro_common::read_system_dark());
            }
        });
        Follower
    }
}
