//! One task writes all drafts in order, so older text never replaces newer.

use std::collections::HashMap;
use std::sync::OnceLock;

use matrix_sdk::ruma::{EventId, RoomId};
use matrix_sdk::{Client, ComposerDraft, ComposerDraftType};
use tokio::sync::{mpsc, oneshot};

// `(key, text)` per draft, replying with the failed keys. An empty batch is a barrier: its reply
// comes after every earlier batch.
type Job = (Client, Vec<(String, String)>, oneshot::Sender<Vec<String>>);

pub(super) fn send(
    client: Client,
    entries: Vec<(String, String)>,
) -> oneshot::Receiver<Vec<String>> {
    static WRITER: OnceLock<mpsc::UnboundedSender<Job>> = OnceLock::new();
    let writer = WRITER.get_or_init(|| {
        let (tx, mut rx) = mpsc::unbounded_channel::<Job>();
        crate::support::runtime::spawn_detached(async move {
            while let Some((client, entries, done)) = rx.recv().await {
                let _ = done.send(write(&client, entries).await);
            }
        });
        tx
    });
    let (done, wait) = oneshot::channel();
    let _ = writer.send((client, entries, done));
    wait
}

fn place(
    client: &Client,
    key: &str,
) -> Option<(matrix_sdk::Room, Option<matrix_sdk::ruma::OwnedEventId>)> {
    let (room_id, thread) = super::split(key);
    let room = client.get_room(<&RoomId>::try_from(room_id).ok()?)?;
    let thread = thread.map(EventId::parse).transpose().ok()?;
    Some((room, thread))
}

async fn write(client: &Client, entries: Vec<(String, String)>) -> Vec<String> {
    let mut failed = Vec::new();
    for (key, text) in entries {
        let Some((room, thread)) = place(client, &key) else {
            continue;
        };
        let result = if text.is_empty() {
            room.clear_composer_draft(thread.as_deref()).await
        } else {
            let draft = ComposerDraft {
                plain_text: text,
                html_text: None,
                draft_type: ComposerDraftType::NewMessage,
                attachments: Vec::new(),
            };
            room.save_composer_draft(draft, thread.as_deref()).await
        };
        if let Err(error) = result {
            // Don't log the text, as it's message content.
            tracing::warn!(%error, "failed to save draft");
            failed.push(key);
        }
    }
    failed
}

async fn text_of(room: &matrix_sdk::Room, thread: Option<&EventId>) -> Option<String> {
    match room.load_composer_draft(thread).await {
        Ok(draft) => draft
            .map(|draft| draft.plain_text)
            .filter(|text| !text.is_empty()),
        Err(error) => {
            tracing::warn!(%error, "failed to read draft");
            None
        }
    }
}

pub(super) async fn read_rooms(client: &Client, rooms: &[String]) -> HashMap<String, String> {
    let mut found = HashMap::new();
    for room_id in rooms {
        let Some((room, _)) = place(client, room_id) else {
            continue;
        };
        if let Some(text) = text_of(&room, None).await {
            found.insert(room_id.clone(), text);
        }
    }
    found
}

pub(super) async fn read_thread(client: &Client, room_id: &str, thread: &str) -> Option<String> {
    let (room, thread) = place(client, &super::key(room_id, Some(thread)))?;
    text_of(&room, thread.as_deref()).await
}
