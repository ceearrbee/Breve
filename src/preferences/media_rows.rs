use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;

use super::Preferences;
use crate::domain::media_preview::MediaPolicy;
use crate::domain::parental::Limit;
use crate::support::advanced::lock_while_blocked;

impl Preferences {
    pub(super) fn connect_media_rows(&self) {
        let imp = self.imp();
        if imp.media_rows_connected.replace(true) {
            return;
        }
        imp.media_previews_row
            .connect_selected_notify(weak!(self as prefs, move |row| {
                let policy = MediaPolicy::from_index(row.selected());
                prefs.write_media_setting(move |client| async move {
                    crate::matrix::media_preview::set_media_policy(&client, policy).await
                });
            }));
        imp.invite_avatars_row
            .connect_active_notify(weak!(self as prefs, move |row| {
                let show = row.is_active();
                prefs.write_media_setting(move |client| async move {
                    crate::matrix::media_preview::set_invite_avatars(&client, show).await
                });
            }));
        crate::application::listen(
            self,
            crate::application::Signal::MediaPreview,
            weak!(self as prefs, move || prefs.seed_media_rows()),
        );
        self.seed_media_rows();
        lock_while_blocked(&*imp.media_previews_row, Limit::PrivateMedia);
        lock_while_blocked(&*imp.invite_avatars_row, Limit::InvitePictures);
    }

    fn seed_media_rows(&self) {
        let Some(config) = crate::matrix::media_preview::current() else {
            return;
        };
        let imp = self.imp();
        imp.seeding_media.set(true);
        imp.media_previews_row.set_selected(config.media.index());
        imp.invite_avatars_row.set_active(config.invite_avatars);
        imp.seeding_media.set(false);
        imp.media_group.set_visible(true);
    }

    fn write_media_setting<F, Fut>(&self, op: F)
    where
        F: FnOnce(matrix_sdk::Client) -> Fut + 'static,
        Fut: std::future::Future<Output = Result<(), crate::domain::error_text::Failure>>
            + Send
            + 'static,
    {
        if self.imp().seeding_media.get() {
            return;
        }
        let Some(client) = self.client() else {
            return;
        };
        crate::support::widgets::on_tokio(self, op(client), |prefs, result| match result {
            Ok(Ok(())) => crate::application::emit(crate::application::Signal::MediaPreview),
            Err(_) => prefs.seed_media_rows(),
            Ok(Err(error)) => {
                tracing::warn!(%error, "failed to change media setting");
                crate::support::widgets::toast_near(
                    prefs,
                    &error.after(&gettext("Couldn't update media setting")),
                );
                prefs.seed_media_rows();
            }
        });
    }
}
