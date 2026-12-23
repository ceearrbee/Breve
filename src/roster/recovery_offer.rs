use adw::prelude::*;
use gettextrs::gettext;

use super::RosterView;

pub(super) fn offer_due(user_id: &str, offered: &[String]) -> bool {
    !user_id.is_empty() && !offered.iter().any(|known| known == user_id)
}

fn with_offered(user_id: &str, offered: &[String]) -> Vec<String> {
    let mut list = offered.to_vec();
    if !list.iter().any(|known| known == user_id) {
        list.push(user_id.to_owned());
    }
    list
}

impl RosterView {
    pub(super) fn offer_recovery_when_free(&self, user_id: String, generation: u64) {
        // A sign-out ends the wait. The offer belongs to that account.
        if !crate::matrix::session_is(generation) {
            return;
        }
        if !crate::onboarding::busy() {
            self.offer_recovery(&user_id);
            return;
        }
        glib::timeout_add_seconds_local_once(
            2,
            weak!(self as view, move || view
                .offer_recovery_when_free(user_id, generation)),
        );
    }

    fn offer_recovery(&self, user_id: &str) {
        let offered = crate::settings::RECOVERY_OFFERED.get();
        if !offer_due(user_id, &offered) {
            return;
        }
        crate::settings::RECOVERY_OFFERED.set(&with_offered(user_id, &offered));
        let dialog = crate::support::widgets::alert(
            Some(&gettext("Turn On Recovery?")),
            Some(&crate::security::recovery_reason()),
            &[
                ("later", &gettext("Not Now")),
                ("recovery", &gettext("Turn On Recovery")),
            ],
        );
        dialog.set_response_appearance("recovery", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("recovery"));
        dialog.connect_response(
            Some("recovery"),
            weak!(self as view, move |_, _| {
                crate::logging::warn_err(
                    "app.security action not found",
                    view.activate_action("app.security", None),
                );
            }),
        );
        dialog.present(Some(self));
    }
}

#[cfg(test)]
mod tests {
    use super::{offer_due, with_offered};

    #[test]
    fn each_account_is_asked_once() {
        let offered = with_offered("@alice:example.org", &[]);
        assert!(!offer_due("@alice:example.org", &offered));
        assert!(offer_due("@bob:example.org", &offered));
        assert_eq!(with_offered("@alice:example.org", &offered), offered);
    }

    #[test]
    fn account_without_id_not_asked() {
        assert!(!offer_due("", &[]));
    }
}
