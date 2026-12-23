use super::*;
use crate::shell::updates::Release;

pub(crate) enum UpdateOutcome {
    Available(Release),
    Current,
    Failed,
}

impl MatrixClientApplication {
    pub(super) fn start_update_checks(&self) {
        self.setup_download_update_action();

        glib::timeout_add_seconds_local_once(
            crate::shell::updates::FIRST_CHECK_DELAY_SECONDS,
            weak!(self as app, move || app.check_for_update_quietly()),
        );

        glib::timeout_add_seconds_local(
            crate::shell::updates::CHECK_INTERVAL_SECONDS,
            glib::clone!(
                #[weak(rename_to = app)]
                self,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    app.check_for_update_quietly();
                    glib::ControlFlow::Continue
                }
            ),
        );
    }

    fn setup_download_update_action(&self) {
        let action = gio::SimpleAction::new("download-update", None);
        action.connect_activate(weak!(self as app, move |_, _| {
            crate::support::uri::open(&crate::shell::updates::download_url());
            // Mark seen before the clear, so the next hourly check doesn't bring the dot back.
            crate::window::main_menu_seen();
            // Removes the menu item until the next hourly check finds the release again.
            app.imp().latest_release.replace(None);
            super::emit(super::Signal::Update);
        }));
        self.add_action(&action);
    }

    fn check_for_update_quietly(&self) {
        if !crate::settings::UPDATE_CHECK.get() {
            return;
        }
        glib::spawn_future_local(weak!(self as app, async move {
            app.check_for_update().await;
        }));
    }

    pub(crate) async fn check_for_update(&self) -> UpdateOutcome {
        tracing::debug!("checking for newer published version");
        match crate::support::runtime::spawn_tokio_try(crate::shell::updates::fetch()).await {
            Ok(Some(release)) => {
                if crate::shell::updates::is_newer(
                    &release.version,
                    &crate::shell::updates::running_version(),
                ) {
                    self.announce_update(&release);
                    UpdateOutcome::Available(release)
                } else {
                    UpdateOutcome::Current
                }
            }
            Ok(None) => {
                tracing::debug!("update file names no version");
                UpdateOutcome::Failed
            }
            Err(reason) => {
                tracing::debug!(%reason, "update check didn't finish");
                UpdateOutcome::Failed
            }
        }
    }

    fn announce_update(&self, release: &Release) {
        tracing::info!(version = %release.version, "newer version published");
        self.imp().latest_release.replace(Some(release.clone()));
        super::emit(super::Signal::Update);

        if crate::settings::UPDATE_ANNOUNCED.get() == release.version {
            return;
        }
        crate::settings::UPDATE_ANNOUNCED.set(&release.version);

        self.post_update_notice(release);
    }

    // Uses D-Bus instead of `GNotification`, which needs an installed desktop file that an
    // `AppImage` lacks.
    fn post_update_notice(&self, release: &Release) {
        let (title, button) = crate::shell::updates::banner_copy(&release.version);
        let body = crate::shell::updates::notice_body(release);
        let (pressed, mut press) = tokio::sync::mpsc::unbounded_channel();
        crate::support::runtime::spawn_detached(async move {
            if let Err(error) =
                crate::matrix::show_action_notice(title, body, button, pressed).await
            {
                tracing::debug!(%error, "failed to show update notification");
            }
        });
        // An async `#[weak]` upgrades before the first await, so upgrade by hand after it.
        let app = self.downgrade();
        glib::spawn_future_local(async move {
            if press.recv().await.is_some() {
                if let Some(app) = app.upgrade() {
                    app.activate_action("download-update", None);
                }
            }
        });
    }

    pub(crate) fn latest_release(&self) -> Option<Release> {
        self.imp().latest_release.borrow().clone()
    }
}

pub(crate) fn latest_release() -> Option<Release> {
    super::instance().and_then(|app| app.latest_release())
}
