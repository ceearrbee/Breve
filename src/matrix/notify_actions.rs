use gettextrs::gettext;
use matrix_sdk::ruma::{OwnedEventId, OwnedRoomId};

const OPEN: &str = "default";
const MARK_READ: &str = "mark-read";
const REPLY: &str = "reply";
const DECLINE: &str = "decline";
pub(crate) const INLINE_REPLY: &str = "inline-reply";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NotifAction {
    Open,
    MarkRead,
    Reply,
    /// Text to send to the room. Never log it.
    ReplyText(String),
    Decline,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NotifThread {
    pub root: OwnedEventId,
    pub latest: OwnedEventId,
}

/// `token` is the activation token that lets the window take focus on Wayland.
#[derive(Debug, Clone)]
pub(crate) struct NotifEvent {
    pub room_id: OwnedRoomId,
    pub thread: Option<NotifThread>,
    pub action: NotifAction,
    pub token: Option<String>,
}

/// `(key, label)` pairs in the order of the spec's flat list.
pub(crate) fn buttons(
    is_invite: bool,
    inline_reply: bool,
    ring: bool,
) -> Vec<(&'static str, String)> {
    let mut buttons = vec![(OPEN, gettext("Open"))];
    if ring {
        buttons.push((DECLINE, gettext("Decline")));
    } else if !is_invite {
        buttons.push((MARK_READ, gettext("Mark as Read")));
        let reply = if inline_reply { INLINE_REPLY } else { REPLY };
        buttons.push((reply, gettext("Reply")));
    }
    buttons
}

pub(crate) fn parse(key: &str) -> Option<NotifAction> {
    match key {
        OPEN => Some(NotifAction::Open),
        MARK_READ => Some(NotifAction::MarkRead),
        REPLY | INLINE_REPLY => Some(NotifAction::Reply),
        DECLINE => Some(NotifAction::Decline),
        _ => None,
    }
}

pub(crate) fn typed_reply(text: &str) -> NotifAction {
    let text = text.trim();
    if text.is_empty() {
        NotifAction::Reply
    } else {
        NotifAction::ReplyText(text.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::{buttons, parse, typed_reply, NotifAction, INLINE_REPLY};

    #[test]
    fn message_buttons_invite_opens() {
        let keys = |is_invite, inline| -> Vec<&str> {
            buttons(is_invite, inline, false)
                .into_iter()
                .map(|(key, _)| key)
                .collect()
        };
        assert_eq!(keys(false, false), ["default", "mark-read", "reply"]);
        assert_eq!(keys(false, true), ["default", "mark-read", INLINE_REPLY]);
        assert_eq!(keys(true, true), ["default"]);
        let ring: Vec<&str> = buttons(false, true, true)
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        assert_eq!(ring, ["default", "decline"], "ring buttons");
        assert_eq!(parse("decline"), Some(NotifAction::Decline));
        assert!(buttons(false, false, false)
            .iter()
            .all(|(_, label)| !label.is_empty()));
    }

    #[test]
    fn keys_parse_or_give_none() {
        assert_eq!(parse("default"), Some(NotifAction::Open));
        assert_eq!(parse("mark-read"), Some(NotifAction::MarkRead));
        assert_eq!(parse("reply"), Some(NotifAction::Reply));
        assert_eq!(parse(INLINE_REPLY), Some(NotifAction::Reply));
        assert_eq!(parse("download"), None);
        assert_eq!(parse(""), None);
    }

    #[test]
    fn empty_typed_reply_opens_room() {
        assert_eq!(
            typed_reply("  see you at 5 \n"),
            NotifAction::ReplyText("see you at 5".to_owned())
        );
        assert_eq!(typed_reply(" \n\t"), NotifAction::Reply);
        assert_eq!(typed_reply(""), NotifAction::Reply);
    }
}
