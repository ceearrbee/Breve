use adw::prelude::*;
use gettextrs::gettext;
use matrix_sdk::Client;

use crate::domain::profile_scope;
use crate::matrix::KeptProfile;
use crate::support::generation::Generation;

/// If no room has its own avatar, `plain` true shows the usual confirmation and false calls
/// `on_confirm` at once.
pub(crate) fn confirm(
    parent: &impl IsA<gtk::Widget>,
    client: Client,
    plain: bool,
    on_confirm: impl Fn(Vec<KeptProfile>) + 'static,
) {
    let number = LOOKUP.with(Generation::bump);
    let parent = parent.as_ref().downgrade();
    glib::spawn_future_local(async move {
        let kept = crate::support::runtime::spawn_tokio(async move {
            crate::matrix::own_room_avatars(&client).await
        })
        .await;
        if !LOOKUP.with(|lookup| lookup.is_current(number)) {
            return;
        }
        let Some(parent) = parent.upgrade() else {
            return;
        };
        match next_step(kept, plain) {
            Step::Stop => {}
            Step::Failed(error) => {
                tracing::warn!(%error, "failed to read current or room pictures");
                let dialog = crate::support::widgets::alert(
                    Some(&gettext("Can't Change Picture")),
                    Some(&gettext(
                        "Breve couldn't read your current picture or your profile in a room. Try again.",
                    )),
                    &[("close", &gettext("Close"))],
                );
                dialog.present(Some(&parent));
            }
            Step::Ask(kept) => ask(&parent, kept, on_confirm),
            Step::Confirm => crate::chat::confirm_profile_change_on(
                &parent,
                &profile_scope::ProfileChange::AccountAvatar,
                move || on_confirm(Vec::new()),
            ),
            Step::Change => on_confirm(Vec::new()),
        }
    });
}

thread_local! {
    // The newest request wins: an older lookup's answer would act on a picture the user replaced.
    static LOOKUP: Generation = const { Generation::new() };
}

#[derive(Debug, PartialEq)]
enum Step {
    Stop,
    Failed(String),
    Ask(Vec<KeptProfile>),
    Confirm,
    Change,
}

// A failed lookup stops the change, as overwriting room avatars unasked can't be undone.
fn next_step(
    kept: Result<Result<Vec<KeptProfile>, String>, crate::support::runtime::Panicked>,
    plain: bool,
) -> Step {
    match kept {
        Err(_) => Step::Stop,
        Ok(Err(error)) => Step::Failed(error),
        Ok(Ok(kept)) if !kept.is_empty() => Step::Ask(kept),
        Ok(Ok(_)) if plain => Step::Confirm,
        Ok(Ok(_)) => Step::Change,
    }
}

fn ask(
    parent: &gtk::Widget,
    kept: Vec<KeptProfile>,
    on_confirm: impl Fn(Vec<KeptProfile>) + 'static,
) {
    let names: Vec<String> = kept.iter().map(|room| room.room_name.clone()).collect();
    let words = profile_scope::keep_choice(&names);
    let dialog = crate::support::widgets::alert(
        Some(&words.heading),
        Some(&words.body),
        &[
            ("cancel", &gettext("Cancel")),
            ("all", &words.change_all),
            ("keep", &words.keep),
        ],
    );
    dialog.set_response_appearance("keep", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("keep"));
    dialog.connect_response(None, move |_, response| match response {
        "keep" => on_confirm(kept.clone()),
        "all" => on_confirm(Vec::new()),
        _ => {}
    });
    dialog.present(Some(parent));
}

pub(crate) async fn finish(client: &Client, kept: &[KeptProfile]) -> (String, Option<String>) {
    if kept.is_empty() {
        return (
            profile_scope::receipt(&profile_scope::ProfileChange::AccountAvatar),
            None,
        );
    }
    let missed = crate::matrix::keep_room_avatars(client, kept).await;
    let receipt = profile_scope::kept_receipt(kept.len() - missed.len());
    (
        receipt,
        (!missed.is_empty()).then(|| profile_scope::not_kept(&missed)),
    )
}

#[cfg(test)]
mod ctrl_w_tests {
    use adw::prelude::*;

    #[test]
    fn question_closes_on_ctrl_w() {
        skip_without_gtk!();
        let window = adw::Window::new();
        window.present();
        super::ask(window.upcast_ref(), Vec::new(), |_| {});
        let dialog = window.visible_dialog().expect("the confirmation dialog");
        let closes = crate::support::dialog::closes_on_ctrl_w(&dialog);
        window.destroy();
        assert!(closes);
    }
}

#[cfg(test)]
mod tests {
    use super::{next_step, Step};
    use crate::support::runtime::Panicked;

    #[test]
    fn panicked_lookup_stops() {
        assert_eq!(next_step(Err(Panicked), false), Step::Stop);
        assert_eq!(next_step(Err(Panicked), true), Step::Stop);
    }

    #[test]
    fn no_avatars_confirm_or_change() {
        assert_eq!(next_step(Ok(Ok(Vec::new())), true), Step::Confirm);
        assert_eq!(next_step(Ok(Ok(Vec::new())), false), Step::Change);
    }

    #[test]
    fn lookup_error_fails_either_way() {
        let failed = || Ok(Err("offline".to_owned()));
        assert_eq!(
            next_step(failed(), true),
            Step::Failed("offline".to_owned())
        );
        assert_eq!(
            next_step(failed(), false),
            Step::Failed("offline".to_owned())
        );
    }
}
