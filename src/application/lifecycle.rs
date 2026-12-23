use gettextrs::gettext;

use super::*;

impl MatrixClientApplication {
    pub(super) fn setup_window_lifecycle(&self, window: &MatrixClientWindow) {
        // Release the background hold on map, so closing the last window quits again.
        window.connect_map(weak!(self as app, move |_| app.release_background_hold()));
        window.connect_close_request(glib::clone!(
            #[weak(rename_to = app)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |window| {
                if app.imp().quitting.get() || app.imp().session.borrow().is_none() {
                    return glib::Propagation::Proceed;
                }
                match crate::settings::close_action() {
                    crate::settings::CloseAction::Ask => app.prompt_close(window),
                    crate::settings::CloseAction::Background => app.run_in_background(window),
                    crate::settings::CloseAction::Quit => app.quit_app(),
                }
                glib::Propagation::Stop
            }
        ));
    }

    pub(super) fn prompt_close(&self, window: &MatrixClientWindow) {
        let can_return = crate::settings::background_can_return();
        let body = if can_return {
            gettext("Run in the background to sync messages.")
        } else {
            gettext("This desktop can't reopen hidden windows, so closing will quit.")
        };
        let dialog = adw::AlertDialog::new(Some(&gettext("Close Breve?")), Some(&body));
        let remember = gtk::CheckButton::with_label(&gettext("Do not ask again"));
        remember.set_halign(gtk::Align::Center);
        dialog.set_extra_child(Some(&remember));
        dialog.add_response("cancel", &gettext("Cancel"));
        if can_return {
            dialog.add_response("background", &gettext("Run in Background"));
        }
        dialog.add_response("quit", &gettext("Quit"));
        if can_return {
            dialog.set_response_appearance("background", adw::ResponseAppearance::Suggested);
        }
        dialog.set_default_response(Some(if can_return { "background" } else { "quit" }));
        // Escape cancels, so a dismiss key can't hide the window.
        dialog.set_close_response("cancel");
        crate::support::dialog::close_on_ctrl_w(&dialog);
        dialog.connect_response(
            None,
            glib::clone!(
                #[weak(rename_to = app)]
                self,
                #[weak]
                window,
                #[weak]
                remember,
                move |_, response| {
                    if response == "cancel" {
                        return;
                    }
                    let action = if response == "quit" {
                        crate::settings::CloseAction::Quit
                    } else {
                        crate::settings::CloseAction::Background
                    };
                    if remember.is_active() {
                        crate::settings::set_close_action(action);
                    }
                    if action == crate::settings::CloseAction::Quit {
                        app.quit_app();
                    } else {
                        app.run_in_background(&window);
                    }
                }
            ),
        );
        dialog.present(Some(window));
    }

    pub(super) fn run_in_background(&self, window: &MatrixClientWindow) {
        window.set_visible(false);
        if self.imp().background_guard.borrow().is_none() {
            let guard = self.hold();
            self.imp().background_guard.replace(Some(guard));
        }
        crate::shell::background::renew();
        self.announce_background();
    }

    pub(super) fn release_background_hold(&self) {
        self.imp().background_guard.take();
    }

    fn announce_background(&self) {
        if crate::shell::tray::available() || crate::settings::BACKGROUND_NOTICE_SHOWN.get() {
            return;
        }
        crate::settings::BACKGROUND_NOTICE_SHOWN.set(true);
        let (pressed, mut press) = tokio::sync::mpsc::unbounded_channel();
        let title = gettext("Breve is still running");
        let body = gettext("Syncing messages in the background.");
        let button = gettext("Show");
        crate::support::runtime::spawn_detached(async move {
            if let Err(error) =
                crate::matrix::show_action_notice(title, body, button, pressed).await
            {
                tracing::debug!(%error, "failed to show background notice");
            }
        });
        glib::spawn_future_local(weak!(self as app, async move {
            if press.recv().await.is_some() {
                app.present_roster();
            }
        }));
    }

    pub(super) fn present_roster(&self) {
        if let Some(window) = self.roster_window() {
            window.set_visible(true);
            window.present();
        } else {
            self.activate();
        }
    }

    pub(super) fn setup_tray(&self) {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        crate::shell::tray::spawn(tx);
        crate::shell::tray::show(unread_total());
        glib::spawn_future_local(weak!(self as app, async move {
            while let Some(command) = rx.recv().await {
                match command {
                    crate::shell::tray::TrayCommand::Show => app.present_roster(),
                    crate::shell::tray::TrayCommand::Quit => app.quit_app(),
                }
            }
        }));
    }

    pub(crate) fn is_quitting(&self) -> bool {
        self.imp().quitting.get()
    }

    pub(super) fn quit_app(&self) {
        self.quit_then(false);
    }

    pub(super) fn quit_then(&self, restart: bool) {
        let app = self.downgrade();
        // Ask about recordings first, so a Cancel here leaves the exports running.
        crate::chat_window::confirm_discard_recordings(self.upcast_ref(), move |agreed| {
            if let Some(app) = app.upgrade() {
                app.quit_after_exports(agreed.to_vec(), restart);
            }
        });
    }

    fn quit_after_exports(&self, agreed: Vec<crate::room_tab::RoomTab>, restart: bool) {
        // After Run in Background the active window is hidden and a dialog on it never shows.
        let mut parent = self.active_window();
        if crate::dialogs::room_export::live::count() > 0
            && !parent
                .as_ref()
                .is_some_and(gtk::prelude::WidgetExt::is_visible)
        {
            self.present_roster();
            parent = self.roster_window().map(gtk::prelude::Cast::upcast);
        }
        let app = self.downgrade();
        crate::dialogs::room_export::live::before_quit(
            parent
                .as_ref()
                .map(gtk::prelude::Cast::upcast_ref::<gtk::Widget>),
            move || {
                if let Some(app) = app.upgrade() {
                    crate::chat_window::delete_held_recordings(&agreed);
                    if restart {
                        crate::support::relaunch::commit();
                    }
                    app.quit_now();
                }
            },
        );
    }

    #[cfg(unix)]
    pub(super) fn quit_on_signals(&self) {
        let app = self.downgrade();
        let (first, stopped) = tokio::sync::oneshot::channel();
        crate::support::runtime::spawn_detached(watch_stops(first));
        glib::spawn_future_local(async move {
            let Ok(signal) = stopped.await else {
                return;
            };
            tracing::info!(signal, "stop signal received, quitting");
            let Some(app) = app.upgrade() else {
                return;
            };
            // Kept after the export stops, but a Send or Delete during the stop isn't kept too.
            crate::dialogs::room_export::live::stop_then(move || {
                app.keep_stopped_recordings();
                app.quit_now();
            });
        });
    }

    pub(super) fn quit_now(&self) {
        self.imp().quitting.set(true);
        // A window's save reads the window, so flush before closing.
        crate::support::debounce::flush_kept();
        crate::chat::keep_unsettled_voice_sends();
        for window in self.windows() {
            window.close();
        }
        self.quit();
    }
}

#[cfg(unix)]
#[derive(Debug, PartialEq, Eq)]
enum Stop {
    Quit,
    Exit,
}

// A closed terminal or a signal-forwarding launcher can send one stop twice within this time.
#[cfg(unix)]
const STOP_GRACE: std::time::Duration = std::time::Duration::from_secs(1);

#[cfg(unix)]
fn on_stop(seen: usize, since_first: std::time::Duration) -> Stop {
    if seen <= 1 || since_first < STOP_GRACE {
        Stop::Quit
    } else {
        Stop::Exit
    }
}

#[cfg(unix)]
fn ignored(signal: libc::c_int) -> bool {
    // SAFETY: a null new action only reads the current action into `old`.
    unsafe {
        let mut old: libc::sigaction = std::mem::zeroed();
        libc::sigaction(signal, std::ptr::null(), &raw mut old) == 0
            && old.sa_sigaction == libc::SIG_IGN
    }
}

#[cfg(unix)]
fn stop_signals() -> Vec<libc::c_int> {
    [libc::SIGTERM, libc::SIGINT, libc::SIGHUP]
        .into_iter()
        .filter(|signal| !ignored(*signal))
        .collect()
}

// Installing a tokio listener replaces each signal's default action for the life of the process.
#[cfg(unix)]
async fn watch_stops(first: tokio::sync::oneshot::Sender<libc::c_int>) {
    use tokio::signal::unix::{signal, SignalKind};
    let (sender, mut signals) = tokio::sync::mpsc::unbounded_channel();
    for number in stop_signals() {
        match signal(SignalKind::from_raw(number)) {
            Ok(mut stream) => {
                let sender = sender.clone();
                tokio::spawn(async move {
                    while stream.recv().await.is_some() && sender.send(number).is_ok() {}
                });
            }
            Err(error) => {
                tracing::warn!(%error, number, "failed to install stop signal handler");
            }
        }
    }
    drop(sender);
    let mut first = Some(first);
    let mut seen = 0;
    let mut first_at = None;
    while let Some(number) = signals.recv().await {
        seen += 1;
        let since_first = first_at
            .get_or_insert_with(std::time::Instant::now)
            .elapsed();
        match on_stop(seen, since_first) {
            Stop::Quit => {
                if let Some(first) = first.take() {
                    first.send(number).ok();
                }
            }
            Stop::Exit => {
                // Restore the default action so the signal ends the process as usual, without
                // running exit handlers of a library the GTK thread may be inside.
                // SAFETY: the calls take no pointer and act on this process only.
                unsafe {
                    libc::signal(number, libc::SIG_DFL);
                    libc::raise(number);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn first_stop_quits_second_exits() {
        let later = STOP_GRACE + std::time::Duration::from_millis(1);
        assert_eq!(on_stop(1, std::time::Duration::ZERO), Stop::Quit);
        assert_eq!(on_stop(2, later), Stop::Exit);
        assert_eq!(on_stop(3, later), Stop::Exit);
    }

    #[cfg(unix)]
    #[test]
    fn second_stop_within_grace_quits() {
        assert_eq!(on_stop(2, std::time::Duration::ZERO), Stop::Quit);
        assert_eq!(on_stop(2, STOP_GRACE / 2), Stop::Quit);
    }

    #[cfg(unix)]
    #[test]
    fn ignored_sighup_not_listened_for() {
        assert!(stop_signals().contains(&libc::SIGHUP));
        // SAFETY: this test changes one signal's action and restores it.
        let before = unsafe { libc::signal(libc::SIGHUP, libc::SIG_IGN) };
        let listened = stop_signals();
        // SAFETY: as above.
        unsafe { libc::signal(libc::SIGHUP, before) };
        assert!(!listened.contains(&libc::SIGHUP));
        assert!(listened.contains(&libc::SIGTERM));
    }

    #[test]
    fn background_hold_ends_on_return() {
        skip_without_gtk!();
        let app = crate::test_support::breve_app();
        let guard = app.hold();
        app.imp().background_guard.replace(Some(guard));

        app.release_background_hold();
        assert!(app.imp().background_guard.borrow().is_none());
        app.release_background_hold();
        assert!(app.imp().background_guard.borrow().is_none());
    }
}
