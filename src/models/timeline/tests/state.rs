use crate::support::test_users::ALICE;
use matrix_sdk_test::async_test;
use matrix_sdk_test::event_factory::EventFactory;

use super::sdk::one_event;

#[async_test]
async fn test_pin_names_what_it_pinned() {
    use matrix_sdk::ruma::owned_event_id;
    let items = one_event(
        EventFactory::new()
            .room_pinned_events(vec![
                owned_event_id!("$a:example.org"),
                owned_event_id!("$b:example.org"),
            ])
            .prev_content(
                matrix_sdk::ruma::events::room::pinned_events::RoomPinnedEventsEventContent::new(
                    vec![owned_event_id!("$a:example.org")],
                ),
            )
            .sender(*ALICE),
    )
    .await;
    let line = items
        .iter()
        .filter_map(|item| item.as_event())
        .find_map(|event| super::super::state_line::state_line(event.content(), "Alice"))
        .expect("a state line");
    assert_eq!(line.text, "Alice pinned a message");
    assert_eq!(line.target.as_deref(), Some("$b:example.org"));
}

async fn pack_row(content: serde_json::Value, prev: serde_json::Value) -> super::RowData {
    typed_pack_row("m.room.image_pack", content, prev).await
}

async fn typed_pack_row(
    event_type: &str,
    content: serde_json::Value,
    prev: serde_json::Value,
) -> super::RowData {
    let event = serde_json::json!({
        "type": event_type, "state_key": "kagi", "sender": ALICE.as_str(),
        "event_id": "$pack:example.org", "origin_server_ts": 1,
        "content": content, "unsigned": { "prev_content": prev },
    });
    let raw = matrix_sdk::ruma::serde::Raw::new(&event)
        .expect("json")
        .cast_unchecked();
    let items = one_event(raw).await;
    let item = items
        .iter()
        .find(|item| item.as_event().is_some())
        .expect("an event");
    super::row_data(item, false, 0)
}

#[async_test]
async fn test_cleared_pack_names_the_pack() {
    let before = serde_json::json!({
        "images": { "cat": { "url": "mxc://example.org/a" } },
        "pack": { "display_name": "Kagi" },
    });
    let data = pack_row(serde_json::json!({}), before).await;
    assert_eq!(data.content.kind, super::ItemKind::State);
    assert_eq!(data.room_event_class, super::room_event::OTHER);
    assert!(
        data.content
            .body
            .ends_with("removed the sticker pack “Kagi”"),
        "got {:?}",
        data.content.body
    );
}

#[async_test]
async fn test_pack_breve_writes_has_line() {
    let now = serde_json::json!({ "images": {}, "pack": { "display_name": "Kagi" } });
    let data = typed_pack_row("im.ponies.room_emotes", now, serde_json::json!({})).await;
    assert_eq!(data.content.kind, super::ItemKind::State);
    assert!(
        data.content.body.ends_with("added the sticker pack “Kagi”"),
        "got {:?}",
        data.content.body
    );
}

#[async_test]
async fn test_new_empty_pack_reads_added() {
    let now = serde_json::json!({ "images": {}, "pack": { "display_name": "Kagi" } });
    let data = pack_row(now, serde_json::json!({})).await;
    assert_eq!(data.content.kind, super::ItemKind::State);
    assert!(
        data.content.body.ends_with("added the sticker pack “Kagi”"),
        "got {:?}",
        data.content.body
    );
}

#[async_test]
async fn test_deleted_pack_event_names_no_removal() {
    let event = serde_json::json!({
        "type": "m.room.image_pack", "state_key": "kagi", "sender": ALICE.as_str(),
        "event_id": "$pack:example.org", "origin_server_ts": 1, "content": {},
        "unsigned": { "redacted_because": {
            "type": "m.room.redaction", "sender": "@bob:example.org", "content": {},
            "event_id": "$gone:example.org", "origin_server_ts": 2, "redacts": "$pack:example.org",
        }},
    });
    let raw = matrix_sdk::ruma::serde::Raw::new(&event)
        .expect("json")
        .cast_unchecked();
    let items = one_event(raw).await;
    let item = items
        .iter()
        .find(|item| item.as_event().is_some())
        .expect("an event");
    let body = super::row_data(item, false, 0).content.body;
    assert!(!body.contains("removed"), "{body}");
}
