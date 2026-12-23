//! The new password stays in memory only.

use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;

use super::login::LoginView;
use crate::matrix::{PendingReset, ResetError};

fn reset_ready(email: &str, password: &str) -> bool {
    let email = email.trim();
    let well_formed = email
        .split_once('@')
        .is_some_and(|(name, host)| !name.is_empty() && host.contains('.') && !host.ends_with('.'));
    well_formed && !password.is_empty()
}

fn starts_over(error: &ResetError) -> bool {
    matches!(
        error,
        ResetError::NoEmailReset
            | ResetError::UnknownEmail
            | ResetError::EmailDenied
            | ResetError::WeakPassword
            | ResetError::SessionExpired
    )
}

fn with_signout_note(body: &str) -> String {
    format!(
        "{body} {}",
        gettext("When the password changes, your other devices sign out.")
    )
}

fn reset_server(field: &str, username: &str) -> String {
    let named = if username.trim().is_empty() {
        field
    } else {
        username
    };
    super::login::homeserver_for(field, named)
}

fn reset_message(error: &ResetError) -> String {
    match error {
        ResetError::NoEmailReset => gettext(
            "This homeserver doesn't reset passwords by email. Ask the people who run it.",
        ),
        ResetError::UnknownEmail => {
            gettext("No account uses this email address. Check the address.")
        }
        ResetError::EmailDenied => {
            gettext("The homeserver doesn't accept this email address.")
        }
        ResetError::WeakPassword => gettext(
            "The homeserver says the new password is too weak. Use a longer password.",
        ),
        ResetError::NotVerified => gettext(
            "The link in the email isn't open yet. Open it, then choose Change Password.",
        ),
        ResetError::SessionExpired => gettext(
            "The reset took too long and ended. Choose Send Link to start again.",
        ),
        ResetError::Failed(_) => gettext(
            "Breve couldn't reset your password. Your homeserver may not allow a reset from here, or the connection failed. Check the homeserver address, then try again.",
        ),
    }
}

impl LoginView {
    pub(super) fn start_password_reset(&self) {
        if !self.guarded(Self::start_password_reset) {
            self.ask_password_reset("", "", None);
        }
    }

    fn ask_password_reset(&self, email: &str, password: &str, error: Option<&str>) {
        let email_row = adw::EntryRow::builder()
            .title(gettext("Email address"))
            .text(email)
            .input_purpose(gtk::InputPurpose::Email)
            .build();
        let password_row = adw::PasswordEntryRow::builder()
            .title(gettext("New password"))
            .text(password)
            .build();
        let fields = crate::support::widgets::boxed_list();
        fields.append(&email_row);
        fields.append(&password_row);
        let body = error.map_or_else(
            || {
                gettext(
                    "Enter the email address of your account and a new password. Your homeserver sends a link to that address.",
                )
            },
            ToOwned::to_owned,
        );
        let body = with_signout_note(&body);
        let dialog = crate::support::widgets::confirm_dialog(
            &gettext("Reset Your Password"),
            &body,
            &gettext("Send Link"),
            adw::ResponseAppearance::Suggested,
            glib::clone!(
                #[weak(rename_to = view)]
                self,
                #[weak]
                email_row,
                #[weak]
                password_row,
                move || {
                    let (email, password) = (
                        email_row.text().trim().to_owned(),
                        password_row.text().to_string(),
                    );
                    view.send_reset_link(email, password);
                }
            ),
        );
        dialog.set_extra_child(Some(&fields));
        dialog.set_default_response(Some("confirm"));
        dialog.present(Some(self));
    }

    fn send_reset_link(&self, email: String, password: String) {
        if !reset_ready(&email, &password) {
            let words = gettext("Enter the email address of your account and a new password.");
            self.ask_password_reset(&email, &password, Some(&words));
            return;
        }
        let imp = self.imp();
        let homeserver = reset_server(&imp.homeserver_row.text(), &imp.username_row.text());
        self.set_busy(true);
        glib::spawn_future_local(weak!(self as view, async move {
            let (server, address, secret) = (homeserver, email.clone(), password.clone());
            let result = crate::support::runtime::spawn_tokio_try(async move {
                crate::matrix::begin_password_reset(&server, &address, &secret).await
            })
            .await;
            view.set_busy(false);
            match result {
                Ok(pending) => view.ask_link_opened(pending, email, password, None),
                Err(error) => {
                    tracing::warn!(%error, "password reset failed to start");
                    view.ask_password_reset(&email, &password, Some(&reset_message(&error)));
                }
            }
        }));
    }

    fn ask_link_opened(
        &self,
        pending: PendingReset,
        email: String,
        password: String,
        error: Option<&str>,
    ) {
        let body = error.map_or_else(
            || {
                gettext("Open the link in the email that your homeserver sent to {email}. Then choose Change Password.")
                    .replace("{email}", &email)
            },
            ToOwned::to_owned,
        );
        let body = with_signout_note(&body);
        crate::support::widgets::ask(
            self,
            &gettext("Check Your Email"),
            &body,
            &gettext("Change Password"),
            weak!(self as view, move || {
                view.set_reset_password(pending.clone(), email.clone(), password.clone());
            }),
        );
    }

    fn set_reset_password(&self, pending: PendingReset, email: String, password: String) {
        self.set_busy(true);
        glib::spawn_future_local(weak!(self as view, async move {
            let (held, secret) = (pending.clone(), password.clone());
            let result = crate::support::runtime::spawn_tokio_try(async move {
                crate::matrix::finish_password_reset(&held, &secret).await
            })
            .await;
            view.set_busy(false);
            match result {
                Ok(()) => view.show_password_changed(),
                Err(error) => {
                    tracing::warn!(%error, "password reset did not finish");
                    let words = reset_message(&error);
                    if starts_over(&error) {
                        view.ask_password_reset(&email, &password, Some(&words));
                    } else {
                        view.ask_link_opened(pending, email, password, Some(&words));
                    }
                }
            }
        }));
    }

    fn show_password_changed(&self) {
        self.imp().password_row.set_text("");
        let dialog = crate::support::widgets::alert(
            Some(&gettext("Password Changed")),
            Some(&gettext("Sign in with your new password.")),
            &[("ok", &gettext("OK"))],
        );
        dialog.present(Some(self));
    }
}

#[cfg(test)]
mod tests {
    use super::{
        reset_message, reset_ready, reset_server, starts_over, with_signout_note, ResetError,
    };

    #[test]
    fn dialogs_warn_devices_sign_out() {
        let body = with_signout_note("Open the link.");
        assert!(body.starts_with("Open the link. "), "{body}");
        assert!(body.ends_with("your other devices sign out."), "{body}");
    }

    #[test]
    fn username_user_id_picks_server() {
        assert_eq!(
            reset_server("matrix.org", "@alice:example.org"),
            "example.org"
        );
        assert_eq!(
            reset_server("example.org", "@alice:example.org"),
            "example.org"
        );
    }

    #[test]
    fn plain_username_retains_server_field() {
        assert_eq!(reset_server("matrix.org", "alice"), "matrix.org");
        assert_eq!(reset_server(" matrix.org ", ""), "matrix.org");
        assert_eq!(reset_server("matrix.org", "  "), "matrix.org");
    }

    #[test]
    fn user_id_alone_names_server() {
        assert_eq!(reset_server("@alice:example.org", ""), "example.org");
    }

    #[test]
    fn ended_session_starts_over() {
        assert!(starts_over(&ResetError::SessionExpired));
        assert!(reset_message(&ResetError::SessionExpired).contains("start again"));
    }

    #[test]
    fn first_dialog_needs_both_fields() {
        assert!(reset_ready("alice@example.org", "new"));
        assert!(
            reset_ready(" alice@example.org ", " "),
            "spaces are a password"
        );
        assert!(!reset_ready("alice@example.org", ""));
        for email in [
            "",
            "alice",
            "@example.org",
            "alice@",
            "alice@example",
            "alice@example.",
        ] {
            assert!(!reset_ready(email, "new"), "{email:?}");
        }
    }

    #[test]
    fn refused_input_starts_over() {
        assert!(starts_over(&ResetError::UnknownEmail));
        assert!(starts_over(&ResetError::WeakPassword));
        assert!(starts_over(&ResetError::NoEmailReset));
        assert!(!starts_over(&ResetError::NotVerified));
        assert!(!starts_over(&ResetError::Failed("x".to_owned())));
    }

    #[test]
    fn refusal_messages_hide_server_text() {
        let failed = reset_message(&ResetError::Failed("secret server text".to_owned()));
        assert!(!failed.contains("secret"));
        assert!(reset_message(&ResetError::NotVerified).contains("isn't open yet"));
        assert_ne!(
            reset_message(&ResetError::UnknownEmail),
            reset_message(&ResetError::EmailDenied)
        );
    }
}
