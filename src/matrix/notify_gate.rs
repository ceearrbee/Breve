use super::notifications::{NoticeKind, Notification};
use super::sync::SoundPing;

pub(super) fn cue_of(notification: &Notification) -> SoundPing {
    SoundPing {
        room_id: notification.room_id.clone(),
        kind: notification.kind,
    }
}

pub(super) fn popup_allowed(
    notification: &Notification,
    enabled: bool,
    call_notices: bool,
) -> bool {
    enabled && (!matches!(notification.kind, NoticeKind::Call { .. }) || call_notices)
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::room_id;

    use super::*;

    fn notification(is_mention: bool, is_call: bool) -> Notification {
        Notification {
            room_id: room_id!("!room:example.org").to_owned(),
            title: String::new(),
            room_name: String::new(),
            body: String::new(),
            kind: if is_call {
                NoticeKind::Call { ring: false }
            } else {
                NoticeKind::Message {
                    mention: is_mention,
                }
            },
            sender_avatar: None,
            message_image: None,
            room_avatar: None,
            event_id: None,
            thread_root: None,
            sender: String::new(),
            sender_id: String::new(),
            timestamp_ms: 0,
            content: String::new(),
            emote: false,
        }
    }

    #[test]
    fn message_shows_while_notifications_on() {
        let message = notification(false, false);
        assert!(popup_allowed(&message, true, false));
        assert!(!popup_allowed(&message, false, true));
    }

    #[test]
    fn call_needs_both_switches() {
        let call = notification(false, true);
        assert!(popup_allowed(&call, true, true));
        assert!(!popup_allowed(&call, true, false));
        assert!(!popup_allowed(&call, false, true));
    }

    #[test]
    fn cue_names_room_and_kind() {
        let ping = cue_of(&notification(true, false));
        assert_eq!(ping.room_id.as_str(), "!room:example.org");
        assert_eq!(ping.kind, NoticeKind::Message { mention: true });
        let ping = cue_of(&notification(false, true));
        assert_eq!(ping.kind, NoticeKind::Call { ring: false });
    }
}
