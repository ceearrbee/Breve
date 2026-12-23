use matrix_sdk::ruma::events::room::message::Relation;
use matrix_sdk::ruma::events::{
    AnyMessageLikeEventContent, AnySyncMessageLikeEvent, AnySyncTimelineEvent, MessageLikeEventType,
};
use matrix_sdk::ruma::room_version_rules::RoomVersionRules;

/// Like [`matrix_sdk_ui::timeline::default_event_filter`], but a custom event shows.
pub(crate) fn timeline_event_filter(
    event: &AnySyncTimelineEvent,
    rules: &RoomVersionRules,
) -> bool {
    match event {
        AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomRedaction(ev)) => {
            if ev.redacts(&rules.redaction).is_some() {
                false
            } else {
                ev.event_type() != MessageLikeEventType::Reaction
            }
        }
        AnySyncTimelineEvent::MessageLike(msg) => match msg.original_content() {
            None => msg.event_type() != MessageLikeEventType::Reaction,
            Some(content) => match content {
                AnyMessageLikeEventContent::RoomMessage(message) => {
                    !matches!(message.relates_to, Some(Relation::Replacement(_)))
                }
                AnyMessageLikeEventContent::Reaction(_)
                | AnyMessageLikeEventContent::Beacon(_)
                | AnyMessageLikeEventContent::RtcDecline(_) => false,
                _ => true,
            },
        },
        AnySyncTimelineEvent::State(_) => true,
    }
}
