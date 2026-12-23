//! The SDK shares the keys of earlier messages with an invited user (MSC4268) unless history is
//! visible only from the join or the invite.

use gettextrs::gettext;
use matrix_sdk::ruma::events::room::history_visibility::HistoryVisibility;

/// Mirrors the SDK's rule, which counts an unknown visibility as shared.
pub(crate) fn shares_history(visibility: &HistoryVisibility) -> bool {
    !matches!(
        visibility,
        HistoryVisibility::Joined | HistoryVisibility::Invited
    )
}

/// `encrypted` is `None` if the state didn't load.
pub(crate) fn invite_note(
    visibility: &HistoryVisibility,
    encrypted: Option<bool>,
) -> Option<String> {
    if encrypted == Some(false) {
        return None;
    }
    Some(if shares_history(visibility) {
        gettext("A person you invite also gets the keys for earlier messages")
    } else {
        gettext("A person you invite gets the keys for new messages only")
    })
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::events::room::history_visibility::HistoryVisibility;

    use super::{invite_note, shares_history};

    #[test]
    fn only_joined_invited_history_withheld() {
        for (visibility, shared) in [
            (HistoryVisibility::Shared, true),
            (HistoryVisibility::WorldReadable, true),
            (HistoryVisibility::Joined, false),
            (HistoryVisibility::Invited, false),
            (HistoryVisibility::from("org.example.custom"), true),
        ] {
            assert_eq!(shares_history(&visibility), shared, "{visibility}");
        }
    }

    #[test]
    fn unencrypted_room_has_no_sentence() {
        assert_eq!(invite_note(&HistoryVisibility::Shared, Some(false)), None);
        assert_eq!(invite_note(&HistoryVisibility::Joined, Some(false)), None);
    }

    #[test]
    fn invite_note_encrypted_or_unloaded() {
        for encrypted in [Some(true), None] {
            let shared = invite_note(&HistoryVisibility::Shared, encrypted).expect("a sentence");
            let kept = invite_note(&HistoryVisibility::Joined, encrypted).expect("a sentence");
            assert!(shared.contains("also gets the keys"), "{shared}");
            assert!(kept.contains("new messages only"), "{kept}");
        }
    }
}
