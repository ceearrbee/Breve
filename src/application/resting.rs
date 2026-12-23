use gettextrs::gettext;
use std::cell::Cell;

use adw::prelude::*;

use super::MatrixClientApplication;

const HIDDEN_CLASS: &str = "resting-hidden";

thread_local! {
    static NOTICED: Cell<bool> = const { Cell::new(false) };
}

impl MatrixClientApplication {
    pub(super) fn watch_allowed_hours(&self) {
        self.apply_allowed_hours();
        super::parental_rules::follow_limits();
        glib::timeout_add_seconds_local(
            60,
            weak!(
                self as app,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    app.apply_allowed_hours();
                    glib::spawn_future_local(crate::support::parent_lock::load());
                    glib::ControlFlow::Continue
                }
            ),
        );
        crate::support::parent_lock::connect_changed(|| {
            close_inspector();
            if let Some(app) =
                gtk::gio::Application::default().and_downcast::<MatrixClientApplication>()
            {
                app.apply_allowed_hours();
            }
        });
        crate::support::parent_lock::connect_changed(
            crate::onboarding::checklist_card::refresh_all,
        );
        watch_inspector();
        // A window shows after it's added, or again through `present`, so hide it once it shows.
        self.connect_window_added(|app, window| {
            let app = app.downgrade();
            window.connect_visible_notify(move |window| {
                if !window.is_visible() {
                    return;
                }
                let app = app.clone();
                glib::idle_add_local_once(move || {
                    if let Some(app) = app.upgrade() {
                        app.apply_allowed_hours();
                    }
                });
            });
        });
    }

    fn apply_allowed_hours(&self) {
        rest_windows(
            &self.windows(),
            crate::support::parent_lock::resting_until(),
        );
        if crate::support::toast::shown_window().is_none() {
            return;
        }
        let closing = crate::support::parent_lock::closing_soon();
        if NOTICED.replace(closing.is_some()) {
            return;
        }
        if let Some(time) =
            closing.and_then(|at| at.format(crate::support::time::hour_minute()).ok())
        {
            crate::support::toast::toast_in_active_window(
                &gettext("Allowed hours end at {time}. Drafts are kept.")
                    .replace("{time}", time.trim()),
            );
        }
    }
}

// The GTK inspector can reopen hidden pages, so close it under Parental Controls. A hidden one can
// show again.
fn watch_inspector() {
    let toplevels = gtk::Window::toplevels();
    let watch = |list: &gtk::gio::ListModel, from: u32, count: u32| {
        for window in (from..from + count)
            .filter_map(|index| list.item(index).and_downcast::<gtk::Window>())
            .filter(|window| window.type_().name().starts_with("GtkInspector"))
        {
            window.connect_visible_notify(|window| {
                if window.is_visible() {
                    glib::idle_add_local_once(close_inspector);
                }
            });
            glib::idle_add_local_once(close_inspector);
        }
    };
    watch(&toplevels, 0, toplevels.n_items());
    toplevels.connect_items_changed(move |list, at, _, added| watch(list, at, added));
}

fn close_inspector() {
    if crate::support::parent_lock::is_on() {
        gtk::Window::set_interactive_debugging(false);
    }
}

// Settings stays, so a parent can unlock and change the hours.
fn rest_windows(windows: &[gtk::Window], until: Option<u8>) {
    for window in windows {
        if let Some(main) = window.downcast_ref::<crate::window::MatrixClientWindow>() {
            main.set_resting(until);
        } else if !window.is::<crate::preferences::Preferences>() {
            match until {
                Some(_) if window.is_visible() => {
                    window.add_css_class(HIDDEN_CLASS);
                    window.set_visible(false);
                }
                None if window.has_css_class(HIDDEN_CLASS) => {
                    window.remove_css_class(HIDDEN_CLASS);
                    window.set_visible(true);
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resting_hides_other_windows() {
        skip_without_gtk!();
        let app = crate::test_support::registered_app();
        let main = crate::window::MatrixClientWindow::new(&app);
        let settings = crate::preferences::Preferences::default();
        settings.set_application(Some(&app));
        let saved = gtk::Window::builder().application(&app).build();
        let closed = gtk::Window::builder().application(&app).build();
        for window in [
            main.upcast_ref::<gtk::Window>(),
            settings.upcast_ref(),
            &saved,
        ] {
            window.set_visible(true);
        }
        rest_windows(&app.windows(), Some(7));
        assert!(!saved.is_visible(), "a secondary window hides");
        assert!(settings.is_visible(), "Settings stays");
        assert!(main.is_visible(), "main window rests");
        rest_windows(&app.windows(), None);
        assert!(saved.is_visible(), "shows again later");
        assert!(!closed.is_visible(), "user-hidden stays hidden");
        for window in app.windows() {
            window.destroy();
        }
    }
}
