use gettextrs::gettext;

use super::*;
use crate::domain::sign_out::{Remedy, Risk};

const UPLOAD_WAIT: std::time::Duration = std::time::Duration::from_secs(120);

thread_local! {
    static REASK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn logout_copy(risk: Risk) -> (String, String, String) {
    let lose = || gettext("Sign Out and Lose Your Encrypted Messages?");
    let anyway = || gettext("Sign Out Anyway");
    match risk {
        Risk::Safe => (
            gettext("Sign Out?"),
            gettext(
                "Recovery is on. To read your encrypted messages again, sign in and use your recovery key or another device.",
            ),
            gettext("Sign Out"),
        ),
        Risk::Uploading => (
            gettext("Sign Out Before Your Keys Are Saved?"),
            gettext(
                "Some of this device's keys aren't in your key backup yet. If you sign out now, you may lose access to some encrypted messages.",
            ),
            anyway(),
        ),
        Risk::NoRecovery => (
            lose(),
            gettext(
                "Recovery isn't on. The keys that unlock your encrypted messages are only on this device. If you sign out, you lose access to those messages. Turn on recovery first to keep them.",
            ),
            anyway(),
        ),
        Risk::Incomplete => (
            lose(),
            gettext(
                "Recovery is on for your account, but this device can't use it. Some keys are only on this device, so if you sign out, you lose access to those messages. Verify this device or enter your recovery key first.",
            ),
            anyway(),
        ),
        Risk::Unknown => (
            gettext("Sign Out Without a Known Key Backup?"),
            gettext(
                "Can't confirm whether your key backup has all your keys. Signing out now may lose access to encrypted messages. Export your keys to a file first to keep them.",
            ),
            anyway(),
        ),
    }
}

fn remedy_response(remedy: Remedy) -> (&'static str, String) {
    match remedy {
        Remedy::WaitForUpload => ("wait", gettext("Wait for the Key Backup")),
        Remedy::Recovery => ("recovery", gettext("Turn On Recovery")),
        Remedy::Verify => ("verify", gettext("Verify This Device")),
        Remedy::ExportKeys => ("export", gettext("Export Keys")),
    }
}

pub(super) fn leftover_copy(server_failed: bool, local_failed: bool) -> Option<String> {
    let server = gettext(
        "Couldn't remove this device from your account. It is still in your list of devices; remove it from another device.",
    );
    let local = gettext(
        "Couldn't delete all of this account's data from this device. See the log for details.",
    );
    match (server_failed, local_failed) {
        (false, false) => None,
        (true, false) => Some(server),
        (false, true) => Some(local),
        (true, true) => Some(format!("{server} {local}")),
    }
}

impl MatrixClientApplication {
    pub(super) fn setup_confirm_logout_action(&self, window: &MatrixClientWindow) {
        let action = gio::SimpleAction::new("confirm-logout", None);
        action.connect_activate(glib::clone!(
            #[weak(rename_to = app)]
            self,
            #[weak]
            window,
            move |_, _| app.ask_logout(&window)
        ));
        self.add_action(&action);
    }

    fn ask_logout(&self, window: &MatrixClientWindow) {
        let Some(client) = self.imp().session.borrow().clone() else {
            return;
        };
        crate::support::widgets::on_tokio_ok(
            window,
            async move { crate::matrix::sign_out_facts(&client).await },
            weak!(self as app, move |window, facts| app
                .show_logout_question(window, facts)),
        );
    }

    fn show_logout_question(
        &self,
        window: &MatrixClientWindow,
        facts: crate::domain::sign_out::Facts,
    ) {
        let risk = crate::domain::sign_out::risk(facts);
        let (heading, body, confirm) = logout_copy(risk);
        let dialog = crate::support::widgets::alert(
            Some(&heading),
            Some(&body),
            &[("cancel", &gettext("Cancel"))],
        );
        for (index, remedy) in crate::domain::sign_out::remedies(risk, facts.device_verified)
            .into_iter()
            .enumerate()
        {
            let (id, label) = remedy_response(remedy);
            dialog.add_response(id, &label);
            if index == 0 {
                dialog.set_response_appearance(id, adw::ResponseAppearance::Suggested);
            }
        }
        dialog.add_response("logout", &confirm);
        dialog.set_response_appearance("logout", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.connect_response(
            None,
            glib::clone!(
                #[weak(rename_to = app)]
                self,
                #[weak]
                window,
                move |_, response| match response {
                    "logout" => app.activate_action("logout", None),
                    "recovery" | "verify" | "export" => app.remedy_then_ask(&window),
                    "wait" => app.wait_for_backup_then_ask(&window),
                    _ => {}
                }
            ),
        );
        dialog.present(Some(window));
    }

    fn remedy_then_ask(&self, window: &MatrixClientWindow) {
        let Some(client) = self.imp().session.borrow().clone() else {
            return;
        };
        let session = crate::matrix::current_session_generation();
        let settings = super::present::present_account(window, client, "encryption");
        // A second remedy while Settings is still open must not queue a second question.
        if !REASK.with(|armed| !armed.replace(true)) {
            return;
        }
        let (app, window) = (self.downgrade(), window.downgrade());
        crate::support::widgets::on_close(&settings, move || {
            REASK.with(|armed| armed.set(false));
            // Another account may have signed in meanwhile, and this question was for the old one.
            let same = crate::matrix::current_session_generation() == session;
            if let (true, Some(app), Some(window)) = (same, app.upgrade(), window.upgrade()) {
                app.ask_logout(&window);
            }
        });
    }

    fn wait_for_backup_then_ask(&self, window: &MatrixClientWindow) {
        let Some(client) = self.imp().session.borrow().clone() else {
            return;
        };
        crate::support::widgets::toast_near(
            window,
            &gettext("Sending your keys to the key backup…"),
        );
        crate::support::widgets::on_tokio_ok(
            window,
            async move { crate::matrix::keys_in_backup(&client, UPLOAD_WAIT).await },
            weak!(self as app, move |window, _| app.ask_logout(window)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{leftover_copy, logout_copy, remedy_response, Remedy, Risk};

    #[test]
    fn leftover_message_says_what_remains() {
        assert_eq!(leftover_copy(false, false), None);
        let server = leftover_copy(true, false).expect("the device stays listed");
        assert!(server.contains("still in your list"), "{server}");
        assert!(!server.contains("this account's data"));
        let local = leftover_copy(false, true).expect("data stays");
        assert!(local.contains("this account's data"), "{local}");
        let both = leftover_copy(true, true).expect("both");
        assert!(both.contains("still in your list") && both.contains("this account's data"));
    }

    #[test]
    fn risky_sign_out_names_loss() {
        let (safe_heading, _, safe_button) = logout_copy(Risk::Safe);
        assert!(!safe_heading.to_lowercase().contains("lose"));
        for risk in [
            Risk::Uploading,
            Risk::NoRecovery,
            Risk::Incomplete,
            Risk::Unknown,
        ] {
            let (heading, body, button) = logout_copy(risk);
            assert_ne!(heading, safe_heading, "{risk:?}");
            assert!(body.contains("lose access"), "{risk:?}: {body}");
            assert_ne!(button, safe_button, "{risk:?}");
        }
        let (_, body, _) = logout_copy(Risk::NoRecovery);
        assert!(body.contains("Turn on recovery"));
    }

    #[test]
    fn remedies_have_own_responses() {
        let ids: Vec<&str> = [
            Remedy::WaitForUpload,
            Remedy::Recovery,
            Remedy::Verify,
            Remedy::ExportKeys,
        ]
        .into_iter()
        .map(|remedy| remedy_response(remedy).0)
        .collect();
        assert_eq!(ids, ["wait", "recovery", "verify", "export"]);
    }
}
