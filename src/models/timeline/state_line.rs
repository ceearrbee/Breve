use matrix_sdk::ruma::events::{RedactContent, StateEventContentChange, StaticStateEventContent};
use matrix_sdk_ui::timeline::{
    AnyOtherStateEventContentChange as Change, EventTimelineItem, TimelineItemContent,
};
use serde::Serialize;
use serde_json::Value;

use crate::domain::state_change::{describe, StateLine};

pub(super) fn state_line(content: &TimelineItemContent, sender: &str) -> Option<StateLine> {
    let TimelineItemContent::OtherState(state) = content else {
        return None;
    };
    let (now, before) = values(state.content())?;
    let event_type = content.event_type_str()?;
    describe(&event_type, &now, before.as_ref(), sender, &person)
}

pub(super) fn pack_row_line(event: &EventTimelineItem, sender: &str) -> Option<String> {
    let event_type = event.content().event_type_str()?;
    if !crate::matrix::ROOM_PACK_TYPES.contains(&&*event_type) {
        return None;
    }
    let raw = event.original_json()?;
    let Ok(json) = serde_json::from_str::<Value>(raw.json().get()) else {
        return None;
    };
    // A deleted event is empty, which would read as a removed pack.
    if json.pointer("/unsigned/redacted_because").is_some() {
        return None;
    }
    let content = json.get("content")?;
    let state_key = json
        .get("state_key")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let prev = json.pointer("/unsigned/prev_content");
    Some(crate::domain::state_change::pack_line(
        content, prev, state_key, sender,
    ))
}

fn person(user_id: &str) -> String {
    crate::matrix::user_display_name(user_id)
        .unwrap_or_else(|| crate::domain::matrix_uri::localpart(user_id).to_owned())
}

fn values(change: &Change) -> Option<(Value, Option<Value>)> {
    match change {
        Change::RoomName(change) => json_of(change),
        Change::RoomTopic(change) => json_of(change),
        Change::RoomAvatar(change) => json_of(change),
        Change::RoomCanonicalAlias(change) => json_of(change),
        Change::RoomJoinRules(change) => json_of(change),
        Change::RoomHistoryVisibility(change) => json_of(change),
        Change::RoomGuestAccess(change) => json_of(change),
        Change::RoomPinnedEvents(change) => json_of(change),
        Change::RoomPowerLevels(change) => json_of(change),
        Change::RoomServerAcl(change) => json_of(change),
        _ => None,
    }
}

fn json_of<C>(change: &StateEventContentChange<C>) -> Option<(Value, Option<Value>)>
where
    C: StaticStateEventContent + RedactContent + Serialize,
    C::PossiblyRedacted: Serialize,
{
    match change {
        StateEventContentChange::Original {
            content,
            prev_content,
        } => Some((
            serde_json::to_value(content).ok()?,
            prev_content
                .as_ref()
                .and_then(|prev| serde_json::to_value(prev).ok()),
        )),
        StateEventContentChange::Redacted(_) => None,
    }
}
