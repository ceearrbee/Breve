//! A [`SearchError`] never carries the SDK error text, which can hold the request URL.

use std::collections::HashMap;
use std::time::Duration;

use matrix_sdk::config::RequestConfig;
use matrix_sdk::ruma::api::client::filter::RoomEventFilter;
use matrix_sdk::ruma::api::client::search::search_events::v3::{
    Categories, Criteria, EventContext, OrderBy, Request, SearchKeys,
};
use matrix_sdk::ruma::events::room::message::{MessageType, Relation};
use matrix_sdk::ruma::events::{AnyMessageLikeEvent, AnyTimelineEvent};
use matrix_sdk::ruma::{OwnedRoomId, RoomId};
use matrix_sdk::Client;

// Longer than the SDK's 30 s default: a search reads the account's whole history.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SearchHit {
    pub room_id: String,
    pub event_id: String,
    pub sender: String,
    pub body: String,
    pub timestamp_ms: u64,
    pub edited_ms: Option<u64>,
    pub sender_name: Option<String>,
    pub match_order: u32,
    pub action: bool,
    pub thread_root: Option<String>,
    /// An edit whose message no search found. Timestamps can tie and can't show it.
    pub lone_edit: bool,
    pub kind: crate::domain::message_kind::Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HitTarget<'a> {
    Message {
        room_id: &'a str,
        event_id: &'a str,
    },
    Thread {
        room_id: &'a str,
        root: &'a str,
        event_id: &'a str,
    },
}

impl<'a> HitTarget<'a> {
    pub(crate) fn of(room_id: &'a str, event_id: &'a str, thread_root: Option<&'a str>) -> Self {
        match thread_root {
            Some(root) => Self::Thread {
                room_id,
                root,
                event_id,
            },
            None => Self::Message { room_id, event_id },
        }
    }
}

impl SearchHit {
    pub(crate) fn opens(&self) -> HitTarget<'_> {
        HitTarget::of(&self.room_id, &self.event_id, self.thread_root.as_deref())
    }

    pub(crate) fn needs_thread_lookup(&self) -> bool {
        super::edit_thread::needs_lookup(self.lone_edit, self.thread_root.as_deref())
    }

    /// Event ID and sender. An edit shares its message's event ID, and two senders can share one.
    pub(crate) fn key(&self) -> (String, String) {
        (self.event_id.clone(), self.sender.clone())
    }

    fn is_lone_edit(&self) -> bool {
        self.lone_edit
    }

    fn absorb(&mut self, other: Self) {
        self.match_order = self.match_order.min(other.match_order);
        self.lone_edit = self.lone_edit && other.lone_edit;
        self.timestamp_ms = self.timestamp_ms.min(other.timestamp_ms);
        if self.thread_root.is_none() {
            self.thread_root = other.thread_root;
        }
        if self.sender_name.is_none() {
            self.sender_name = other.sender_name;
        }
        if other.edited_ms > self.edited_ms {
            self.body = other.body;
            self.action = other.action;
            self.kind = other.kind;
            self.edited_ms = other.edited_ms;
        }
    }

    pub(crate) fn line(&self, name: &str) -> String {
        if self.action {
            crate::domain::action::action_text(name, &self.body)
        } else {
            self.body.clone()
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum SearchOrder {
    #[default]
    Newest,
    Oldest,
    BestMatch,
}

impl SearchOrder {
    /// A homeserver can't sort oldest first, so Oldest requests newest first and reverses.
    pub(crate) fn ranked(self) -> bool {
        self == Self::BestMatch
    }

    /// `key` is `(match_order, timestamp_ms)`.
    pub(crate) fn sort<T>(self, items: &mut [T], key: impl Fn(&T) -> (u32, u64)) {
        use std::cmp::Reverse;
        match self {
            Self::Newest => items.sort_by_key(|item| Reverse(key(item).1)),
            Self::Oldest => items.sort_by_key(|item| key(item).1),
            Self::BestMatch => items.sort_by_key(|item| {
                let (rank, at) = key(item);
                (rank, Reverse(at))
            }),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct SearchPage {
    pub hits: Vec<SearchHit>,
    pub next_batch: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SearchError {
    pub no_answer: bool,
    pub code: Option<String>,
}

impl From<crate::support::runtime::Panicked> for SearchError {
    fn from(_: crate::support::runtime::Panicked) -> Self {
        Self {
            no_answer: false,
            code: None,
        }
    }
}

/// No `rooms` means all. `from` is the previous `next_batch`. Encrypted: [`search_device`].
pub(crate) async fn search_messages(
    client: &Client,
    term: &str,
    rooms: &[OwnedRoomId],
    from: Option<String>,
    order: SearchOrder,
) -> Result<SearchPage, SearchError> {
    let mut criteria = Criteria::new(term.to_owned());
    // Body only, as a hit on a room name or topic isn't a message and can leave a page short.
    criteria.keys = Some(vec![SearchKeys::ContentBody]);
    criteria.order_by = Some(if order.ranked() {
        OrderBy::Rank
    } else {
        OrderBy::Recent
    });
    let mut context = EventContext::new();
    context.before_limit = 0u32.into();
    context.after_limit = 0u32.into();
    context.include_profile = true;
    criteria.event_context = context;
    if !rooms.is_empty() {
        let mut filter = RoomEventFilter::default();
        filter.rooms = Some(rooms.to_vec());
        criteria.filter = filter;
    }
    let mut categories = Categories::new();
    categories.room_events = Some(criteria);
    let mut request = Request::new(categories);
    request.next_batch.clone_from(&from);
    let response = client
        .send(request)
        .with_request_config(RequestConfig::new().timeout(SEARCH_TIMEOUT).retry_limit(1))
        .await
        .map_err(|error| classify(&error))?;

    let events = response.search_categories.room_events;
    // A homeserver that returns the token it was given has reached the end.
    let next_batch = super::history::next_token(from.as_deref(), events.next_batch);
    let found = events
        .results
        .into_iter()
        .enumerate()
        .filter_map(|(at, result)| {
            let event = result.result?.deserialize().ok()?;
            let sender_name = result
                .context
                .profile_info
                .get(event.sender())
                .and_then(|profile| profile.displayname.clone());
            hit_of(event, sender_name.as_deref(), at)
        })
        // Synapse adds unverified predecessors.
        .filter(|(hit, _)| rooms.is_empty() || rooms.iter().any(|room| *room == hit.room_id))
        .collect();
    Ok(SearchPage {
        hits: collapse_edit_hits(found),
        next_batch,
    })
}

// An edit keeps its words in `m.new_content`, and its hit takes the ID of the message it edits.
fn hit_of(
    event: AnyTimelineEvent,
    sender_name: Option<&str>,
    at: usize,
) -> Option<(SearchHit, Option<String>)> {
    let AnyTimelineEvent::MessageLike(AnyMessageLikeEvent::RoomMessage(message)) = event else {
        return None;
    };
    let original = message.as_original()?;
    let mut thread_root = None;
    let (event_id, msgtype, edit_id) = match &original.content.relates_to {
        Some(Relation::Replacement(edit)) => (
            edit.event_id.to_string(),
            &edit.new_content.msgtype,
            Some(message.event_id().to_string()),
        ),
        relation => {
            if let Some(Relation::Thread(thread)) = relation {
                thread_root = Some(thread.event_id.to_string());
            }
            (
                message.event_id().to_string(),
                &original.content.msgtype,
                None,
            )
        }
    };
    let hit = SearchHit {
        room_id: message.room_id().to_string(),
        event_id,
        sender: message.sender().to_string(),
        body: body_without_fallback(msgtype, original.content.relates_to.as_ref()),
        timestamp_ms: message.origin_server_ts().0.into(),
        edited_ms: edit_id
            .as_ref()
            .map(|_| message.origin_server_ts().0.into()),
        sender_name: super::names::shown_name(sender_name),
        match_order: u32::try_from(at).unwrap_or(u32::MAX),
        action: matches!(msgtype, MessageType::Emote(_)),
        thread_root,
        lone_edit: edit_id.is_some(),
        kind: super::archive::kind_of(msgtype),
    };
    Some((hit, edit_id))
}

// Edits by other senders drop: only the sender can edit. A lone edit stays.
fn collapse_edit_hits(found: Vec<(SearchHit, Option<String>)>) -> Vec<SearchHit> {
    let mut owners: HashMap<String, String> = HashMap::new();
    for (hit, edit_id) in &found {
        if edit_id.is_none() {
            owners
                .entry(hit.event_id.clone())
                .or_insert_with(|| hit.sender.clone());
        }
    }
    let mut order: Vec<(String, String)> = Vec::new();
    let mut originals: HashMap<(String, String), SearchHit> = HashMap::new();
    let mut edits: HashMap<(String, String), Vec<(SearchHit, String)>> = HashMap::new();
    for (hit, edit_id) in found {
        if owners
            .get(&hit.event_id)
            .is_some_and(|owner| *owner != hit.sender)
        {
            continue;
        }
        let key = (hit.event_id.clone(), hit.sender.clone());
        if !order.contains(&key) {
            order.push(key.clone());
        }
        match edit_id {
            Some(edit_id) => edits.entry(key).or_default().push((hit, edit_id)),
            None => {
                originals.entry(key).or_insert(hit);
            }
        }
    }
    order
        .into_iter()
        .filter_map(|key| {
            collapse_group(
                originals.remove(&key),
                edits.remove(&key).unwrap_or_default(),
            )
        })
        .collect()
}

fn collapse_group(
    original: Option<SearchHit>,
    edits: Vec<(SearchHit, String)>,
) -> Option<SearchHit> {
    let place = edits.iter().map(|(hit, _)| hit.match_order).min();
    let newest = edits.into_iter().max_by(by_age).map(|(hit, _)| hit);
    let mut row = match (original, newest) {
        (Some(mut row), Some(edit)) => {
            row.body = edit.body;
            row.action = edit.action;
            row.kind = edit.kind;
            row.edited_ms = edit.edited_ms;
            row
        }
        (Some(row), None) | (None, Some(row)) => row,
        (None, None) => return None,
    };
    if let Some(place) = place {
        row.match_order = row.match_order.min(place);
    }
    Some(row)
}

fn by_age(left: &(SearchHit, String), right: &(SearchHit, String)) -> std::cmp::Ordering {
    (left.0.timestamp_ms, &left.1).cmp(&(right.0.timestamp_ms, &right.1))
}

const DEVICE_HITS: usize = 2000;

pub(crate) fn body_without_fallback<C>(
    msgtype: &MessageType,
    relation: Option<&Relation<C>>,
) -> String {
    let body = msgtype.body();
    let reply = match relation {
        Some(Relation::Reply(_)) => true,
        Some(Relation::Thread(thread)) => !thread.is_falling_back && thread.in_reply_to.is_some(),
        _ => false,
    };
    if reply {
        matrix_sdk::ruma::events::room::message::sanitize::remove_plain_reply_fallback(body)
            .to_owned()
    } else {
        body.to_owned()
    }
}

pub(crate) async fn search_device(
    client: &Client,
    term: &str,
    room_id: Option<&RoomId>,
) -> Vec<SearchHit> {
    let needle = crate::support::casefold::key(term);
    let rooms = match room_id {
        Some(id) => client.get_room(id).into_iter().collect(),
        None => client.joined_rooms(),
    };
    let mut hits = Vec::new();
    for room in rooms {
        if super::known_encryption(&room.encryption_state()) == Some(false) {
            continue;
        }
        let room_id = room.room_id().to_string();
        for entry in super::archive::read(&room).await {
            if entry.body_state != super::archive::BodyState::Readable
                || !crate::support::casefold::contains(&entry.body, &needle)
            {
                continue;
            }
            hits.push(SearchHit {
                room_id: room_id.clone(),
                event_id: entry.event_id,
                sender: entry.sender,
                body: entry.body,
                timestamp_ms: entry.timestamp_ms,
                edited_ms: entry.edited_ms,
                match_order: u32::MAX,
                action: entry.action,
                thread_root: entry.thread_root,
                lone_edit: entry.lone_edit,
                kind: entry.kind,
                ..SearchHit::default()
            });
        }
    }
    if hits.len() > DEVICE_HITS {
        hits.sort_unstable_by_key(|hit| std::cmp::Reverse(hit.timestamp_ms));
        hits.truncate(DEVICE_HITS);
    }
    hits
}

/// Another sender's hit on the same ID stays apart, so a forged edit can't hide the real one (see
/// [`drop_forged_edits`]).
pub(crate) fn merge_hits(
    mut first: Vec<SearchHit>,
    second: Vec<SearchHit>,
    order: SearchOrder,
) -> Vec<SearchHit> {
    // Keyed by message so the merge is linear on the GTK thread, and reversed so the first hit
    // wins.
    let mut at: HashMap<(String, String), usize> = first
        .iter()
        .enumerate()
        .rev()
        .map(|(index, hit)| (hit.key(), index))
        .collect();
    for hit in second {
        if let Some(&index) = at.get(&hit.key()) {
            first[index].absorb(hit);
        } else {
            at.insert(hit.key(), first.len());
            first.push(hit);
        }
    }
    drop_forged_edits(&mut first);
    order.sort(&mut first, |hit| (hit.match_order, hit.timestamp_ms));
    first
}

// Only the sender can edit. The message can arrive after a forged edit, so this runs on every
// merge.
fn drop_forged_edits(hits: &mut Vec<SearchHit>) {
    let owners: HashMap<String, String> = hits
        .iter()
        .filter(|hit| !hit.is_lone_edit())
        .map(|hit| (hit.event_id.clone(), hit.sender.clone()))
        .collect();
    hits.retain(|hit| {
        !hit.is_lone_edit()
            || owners
                .get(&hit.event_id)
                .is_none_or(|owner| *owner == hit.sender)
    });
}

/// The error text is dropped: it can hold the request URL.
pub(super) fn classify(error: &matrix_sdk::HttpError) -> SearchError {
    let code = error
        .client_api_error_kind()
        .map(|kind| kind.errcode().as_str().to_owned());
    let no_answer = code.is_none() && matches!(error, matrix_sdk::HttpError::Reqwest(_));
    SearchError { no_answer, code }
}

#[cfg(test)]
mod tests;
