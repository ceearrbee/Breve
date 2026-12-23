use matrix_sdk::deserialized_responses::TimelineEvent;
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::Room;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RoomEventEntry {
    pub event_id: String,
    pub sender: String,
    pub state_key: String,
    pub event_type: String,
    pub content: serde_json::Value,
    pub prev: Option<serde_json::Value>,
    pub timestamp_ms: u64,
}

pub(crate) fn room_event_of(raw: &Raw<AnySyncTimelineEvent>) -> Option<RoomEventEntry> {
    let state_key = raw.get_field::<String>("state_key").ok()??;
    let event_type = raw.get_field::<String>("type").ok()??;
    let unsigned = raw
        .get_field::<serde_json::Value>("unsigned")
        .ok()
        .flatten()
        .unwrap_or_default();
    // A deleted pack event is empty, which would read as a removed pack.
    if crate::matrix::ROOM_PACK_TYPES.contains(&event_type.as_str())
        && unsigned.get("redacted_because").is_some()
    {
        return None;
    }
    let prev = unsigned
        .get("prev_content")
        .cloned()
        .filter(serde_json::Value::is_object);
    Some(RoomEventEntry {
        event_id: raw.get_field::<String>("event_id").ok()??,
        sender: raw.get_field::<String>("sender").ok()??,
        state_key,
        event_type,
        content: raw
            .get_field::<serde_json::Value>("content")
            .ok()
            .flatten()
            .unwrap_or_default(),
        prev,
        timestamp_ms: raw.get_field::<u64>("origin_server_ts").ok()??,
    })
}

pub(crate) fn room_events_of<'a>(
    events: impl IntoIterator<Item = &'a Raw<AnySyncTimelineEvent>>,
) -> Vec<RoomEventEntry> {
    events.into_iter().filter_map(room_event_of).collect()
}

pub(crate) async fn read(room: &Room) -> Vec<RoomEventEntry> {
    room_events_of(
        super::cached_events(room)
            .await
            .iter()
            .map(TimelineEvent::raw),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(json: &serde_json::Value) -> Raw<AnySyncTimelineEvent> {
        Raw::new(json).expect("raw json").cast_unchecked()
    }

    #[test]
    fn state_change_is_room_event() {
        let events = [
            raw(&serde_json::json!({
                "type": "m.room.member",
                "event_id": "$join",
                "sender": "@alice:example.org",
                "state_key": "@alice:example.org",
                "origin_server_ts": 10,
                "content": {"membership": "join"},
                "unsigned": {"prev_content": {"membership": "invite"}},
            })),
            raw(&serde_json::json!({
                "type": "m.room.message",
                "event_id": "$msg",
                "sender": "@alice:example.org",
                "origin_server_ts": 20,
                "content": {"msgtype": "m.text", "body": "hi"},
            })),
        ];
        let found = room_events_of(&events);
        assert_eq!(found.len(), 1, "message not room event");
        let join = &found[0];
        assert_eq!(
            (join.event_id.as_str(), join.event_type.as_str()),
            ("$join", "m.room.member")
        );
        assert_eq!(join.state_key, "@alice:example.org");
        assert_eq!(join.timestamp_ms, 10);
        assert_eq!(
            join.prev.as_ref().and_then(|prev| prev.get("membership")),
            Some(&serde_json::json!("invite"))
        );
    }

    #[test]
    fn deleted_pack_event_left_out() {
        let event = |unsigned: serde_json::Value| {
            raw(&serde_json::json!({
                "type": "im.ponies.room_emotes",
                "event_id": "$pack",
                "sender": "@alice:example.org",
                "state_key": "kagi",
                "origin_server_ts": 10,
                "content": {},
                "unsigned": unsigned,
            }))
        };
        let removed = event(serde_json::json!({}));
        let deleted = event(serde_json::json!({ "redacted_because": {} }));
        assert_eq!(room_events_of(&[removed, deleted]).len(), 1);
    }

    #[test]
    fn broken_event_is_left_out() {
        let events = [raw(&serde_json::json!({
            "type": "m.room.name",
            "event_id": "$n",
            "state_key": "",
            "content": {"name": "Books"},
        }))];
        assert!(room_events_of(&events).is_empty());
    }
}
