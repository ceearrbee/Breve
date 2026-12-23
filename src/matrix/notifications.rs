use crate::matrix::media_limiter::under_media_limiter;
use gettextrs::gettext;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use matrix_sdk::latest_events::LatestEventValue;
use matrix_sdk::media::{MediaFormat, MediaRequestParameters, MediaThumbnailSettings};
use matrix_sdk::notification_settings::RoomNotificationMode;
use matrix_sdk::room::RoomMember;
use matrix_sdk::ruma::api::client::media::get_content_thumbnail::v3::Method;
use matrix_sdk::ruma::events::room::encrypted::OriginalSyncRoomEncryptedEvent;
use matrix_sdk::ruma::events::room::message::{MessageFormat, MessageType, Relation};
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk::ruma::events::{AnySyncMessageLikeEvent, AnySyncTimelineEvent};
use matrix_sdk::ruma::push::Action;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{MilliSecondsSinceUnixEpoch, OwnedEventId, OwnedRoomId, UInt, UserId};
use matrix_sdk::Room;

// Post without the avatar after this long, as the SDK download has no timeout.
const AVATAR_TIMEOUT: Duration = Duration::from_secs(10);
const AVATAR_SIZE: u32 = 64;
const IMAGE_EDGE: u32 = 256;

pub(crate) const MENTION_LOG_CAP: usize = 200;

// Cap on plain body characters, as the notification server re-parses and lays out each one.
const NOTIFY_CHARS: usize = 512;

const NOTIFY_HTML_BYTES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoticeKind {
    Message {
        mention: bool,
    },
    /// The buddy list plays the invite cue, so the message cue stays silent.
    Invite,
    Call {
        ring: bool,
    },
    Removal,
}

impl NoticeKind {
    pub(crate) fn message_cue(self) -> Option<bool> {
        match self {
            Self::Message { mention } => Some(mention),
            Self::Invite | Self::Call { .. } | Self::Removal => None,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Notification {
    pub room_id: OwnedRoomId,
    pub title: String,
    pub room_name: String,
    pub body: String,
    pub kind: NoticeKind,
    pub sender_avatar: Option<Vec<u8>>,
    pub message_image: Option<Vec<u8>>,
    pub room_avatar: Option<Vec<u8>>,
    /// `None` if the event didn't parse.
    pub event_id: Option<OwnedEventId>,
    pub thread_root: Option<OwnedEventId>,
    pub sender: String,
    pub sender_id: String,
    pub timestamp_ms: u64,
    /// Plain text for the in-app mentions log regardless of `show_content`. The log is local and
    /// never sent to the OS.
    pub content: String,
    pub emote: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct MentionEntry {
    pub room_id: OwnedRoomId,
    pub room_name: String,
    pub sender: String,
    pub sender_id: String,
    pub body: String,
    pub event_id: OwnedEventId,
    pub timestamp_ms: u64,
    pub emote: bool,
}

pub(crate) async fn history_mentions(client: &matrix_sdk::Client, limit: u32) -> Vec<MentionEntry> {
    use matrix_sdk::ruma::api::client::push::get_notifications::v3 as notif_api;

    let mut request = notif_api::Request::new();
    request.limit = Some(UInt::from(limit));
    request.only = Some("highlight".to_owned());
    let response = match client.send(request).await {
        Ok(response) => response,
        Err(error) => {
            tracing::warn!(
                error = crate::support::net::describe_http(&error),
                "failed to load earlier mentions"
            );
            return Vec::new();
        }
    };
    let mut entries = Vec::new();
    let cards = naming::nicknames(client).await;
    // A homeserver can ignore `limit`, and each item costs a decrypt.
    let page = usize::try_from(limit).unwrap_or(usize::MAX);
    for notification in response.notifications.into_iter().take(page) {
        let Some(room) = client.get_room(&notification.room_id) else {
            continue;
        };
        if let Some(entry) = history_mention_entry(&room, &notification.event, &cards).await {
            entries.push(entry);
        }
    }
    entries
}

async fn history_mention_entry(
    room: &Room,
    event: &Raw<AnySyncTimelineEvent>,
    cards: &serde_json::Value,
) -> Option<MentionEntry> {
    let parsed = event.deserialize().ok()?;
    if parsed.sender() == room.own_user_id() {
        return None;
    }
    let sender = parsed.sender().to_owned();
    let message = match message_text(&parsed) {
        Some(message) => Some(message),
        None => room
            .decrypt_event(
                event.cast_ref_unchecked::<OriginalSyncRoomEncryptedEvent>(),
                None,
            )
            .await
            .ok()
            .and_then(|decrypted| decrypted.raw().deserialize().ok())
            .as_ref()
            .and_then(message_text),
    };
    let member = room.get_member_no_sync(&sender).await.ok().flatten();
    let sender_name = naming::user_name_in(cards, &sender, member.as_ref());
    let room_name = room
        .display_name()
        .await
        .ok()
        .map(|name| name.to_string())
        .unwrap_or_default();
    let emote = message.as_ref().is_some_and(|m| m.emote);
    let sender_id = sender.clone();
    let (sender, body) = mention_text(
        &sender_name,
        message.as_ref().map_or("", |m| m.plain.as_str()),
    );
    Some(MentionEntry {
        room_id: room.room_id().to_owned(),
        room_name,
        sender_id: sender_id.to_string(),
        sender,
        emote,
        body,
        event_id: parsed.event_id().to_owned(),
        timestamp_ms: u64::from(parsed.origin_server_ts().0),
    })
}

pub(super) fn mention_text(sender: &str, body: &str) -> (String, String) {
    let sender = super::shown_name(Some(sender)).unwrap_or_else(|| sender.trim().to_owned());
    (
        sender,
        crate::support::chars::prefix(body, NOTIFY_CHARS).to_owned(),
    )
}

impl Notification {
    pub(crate) fn mention_entry(&self) -> Option<MentionEntry> {
        if self.kind != (NoticeKind::Message { mention: true }) {
            return None;
        }
        let (sender, body) = mention_text(&self.sender, &self.content);
        Some(MentionEntry {
            room_id: self.room_id.clone(),
            room_name: self.room_name.clone(),
            sender,
            sender_id: self.sender_id.clone(),
            body,
            event_id: self.event_id.clone()?,
            timestamp_ms: self.timestamp_ms,
            emote: self.emote,
        })
    }
}

// The room key often arrives seconds after the event, over to-device.
const DECRYPT_ATTEMPTS: u8 = 9;
const DECRYPT_BACKOFF: Duration = Duration::from_secs(2);
// Limit on concurrent waits for a late key, as a busy room with missing keys would otherwise hold
// one 16 s task per notifying event.
const KEY_WAIT_LIMIT: u32 = 8;
static KEY_WAITS: tokio::sync::Semaphore =
    tokio::sync::Semaphore::const_new(KEY_WAIT_LIMIT as usize);

/// `None` for our own messages, backlog from before this session, and events with nothing to show.
pub(crate) async fn build_notification(
    room: &Room,
    event: &Raw<AnySyncTimelineEvent>,
    actions: &[Action],
    show_content: bool,
    session_start: SystemTime,
    layout: layout::Layout,
) -> Option<Notification> {
    let parsed = event.deserialize().ok()?;
    if parsed.sender() == room.own_user_id() || is_ring(&parsed) {
        return None;
    }
    if is_backlog(parsed.origin_server_ts(), session_start) {
        return None;
    }
    let sender = parsed.sender().to_owned();
    let Resolved {
        is_mention,
        stand_in,
        message,
    } = resolve(room, event, &parsed, actions).await?;
    let heading = message_heading(room, &sender, layout).await;
    let body = note_body(
        message.as_ref(),
        heading.is_dm,
        &heading.sender_name,
        show_content,
        &stand_in,
    );
    let images = message_images(
        room,
        heading.member.as_ref(),
        message.as_ref(),
        heading.is_dm,
        show_content,
        layout,
    )
    .await;
    let content = message
        .as_ref()
        .map_or_else(String::new, |m| m.plain.clone());
    let emote = message.as_ref().is_some_and(|m| m.emote);

    Some(Notification {
        room_id: room.room_id().to_owned(),
        title: heading.title,
        room_name: heading.room_name,
        body,
        kind: NoticeKind::Message {
            mention: is_mention,
        },
        sender_avatar: images.sender_avatar,
        message_image: images.message_image,
        room_avatar: images.room_avatar,
        event_id: Some(parsed.event_id().to_owned()),
        thread_root: super::edit_thread::thread_of_event(room, event)
            .await
            .and_then(|root| root.try_into().ok()),
        sender: heading.sender_name,
        sender_id: sender.to_string(),
        timestamp_ms: u64::from(parsed.origin_server_ts().0),
        content,
        emote,
    })
}

struct Resolved {
    is_mention: bool,
    stand_in: String,
    message: Option<Message>,
}

async fn resolve(
    room: &Room,
    event: &Raw<AnySyncTimelineEvent>,
    parsed: &AnySyncTimelineEvent,
    actions: &[Action],
) -> Option<Resolved> {
    // Read the push actions again on the decrypted event, as an encrypted event's actions can't see
    // `m.mentions`.
    let resolved = resolve_message(room, event, parsed).await;
    let decrypted = is_encrypted(parsed);
    if let Resolution::Message(_, raw) | Resolution::Other(raw) = &resolved {
        if decrypted && !still_notifies(room, raw).await {
            return None;
        }
    }
    let is_mention = actions.iter().any(Action::is_highlight)
        || match &resolved {
            Resolution::Message(_, raw) | Resolution::Other(raw) => highlight_for(room, raw).await,
            Resolution::Missing => false,
        };
    let stand_in = match &resolved {
        Resolution::Message(..) => None,
        Resolution::Other(raw) => serde_json::from_str(raw.json().get()).ok(),
        Resolution::Missing => serde_json::from_str(event.json().get()).ok(),
    };
    let stand_in = layout::stand_in(stand_in.as_ref());
    let message = match resolved {
        Resolution::Message(message, _) => Some(message),
        Resolution::Other(_) | Resolution::Missing => None,
    };
    Some(Resolved {
        is_mention,
        stand_in,
        message,
    })
}

struct Heading {
    member: Option<RoomMember>,
    sender_name: String,
    room_name: String,
    title: String,
    is_dm: bool,
}

async fn message_heading(room: &Room, sender: &UserId, layout: layout::Layout) -> Heading {
    let member = room.get_member_no_sync(sender).await.ok().flatten();
    let cards = naming::nicknames(&room.client()).await;
    let sender_name = naming::user_name_in(&cards, sender, member.as_ref());
    let is_dm = room.is_dm();
    let room_name = naming::room_name(room, &cards);
    let space = if layout.room && layout.space && !is_dm {
        naming::space_name(room).await
    } else {
        None
    };
    let title = layout::title(&room_name, space.as_deref(), &sender_name, is_dm, layout);
    Heading {
        member,
        sender_name,
        room_name,
        title,
        is_dm,
    }
}

struct Images {
    sender_avatar: Option<Vec<u8>>,
    message_image: Option<Vec<u8>>,
    room_avatar: Option<Vec<u8>>,
}

async fn message_images(
    room: &Room,
    member: Option<&RoomMember>,
    message: Option<&Message>,
    is_dm: bool,
    show_content: bool,
    layout: layout::Layout,
) -> Images {
    let sender_avatar = if layout.show_sender_avatar {
        member_avatar(member).await
    } else {
        None
    };
    let message_image = if let Some(source) = picture_source(room, message, show_content) {
        message_image_bytes(room, source).await
    } else {
        None
    };
    let room_avatar = if layout::is_showing_room_avatar(is_dm, room.avatar_url().is_some(), layout)
    {
        room_avatar_bytes(room).await
    } else {
        None
    };
    Images {
        sender_avatar,
        message_image,
        room_avatar,
    }
}

fn picture_source(
    room: &Room,
    message: Option<&Message>,
    show_content: bool,
) -> Option<MediaSource> {
    message
        .and_then(|m| m.image_source.clone())
        .filter(|_| super::notification_image::wanted(show_content))
        .filter(|_| super::media_preview::media_allowed(room, false) == Some(true))
}

pub(crate) async fn invite_notification(
    room: &Room,
    layout: layout::Layout,
) -> Option<Notification> {
    let client = room.client();
    if !super::notification_rules::category_allows(
        &client,
        super::notification_rules::Category::Invites,
    )
    .await
    {
        return None;
    }
    let cards = naming::nicknames(&client).await;
    let (title, room_name, room_avatar) = notice_parts(room, &cards, layout).await;
    let inviter =
        room.invite_details().await.ok().map(|details| {
            naming::user_name_in(&cards, &details.inviter_id, details.inviter.as_ref())
        });
    let body = glib::markup_escape_text(&invite_body(inviter.as_deref())).into();
    Some(Notification {
        room_id: room.room_id().to_owned(),
        room_name,
        title,
        body,
        kind: NoticeKind::Invite,
        sender_avatar: None,
        message_image: None,
        room_avatar,
        event_id: None,
        thread_root: None,
        sender: inviter.unwrap_or_default(),
        sender_id: String::new(),
        timestamp_ms: 0,
        content: String::new(),
        emote: false,
    })
}

pub(crate) async fn call_notification(room: &Room, layout: layout::Layout) -> Option<Notification> {
    if room.notification_mode().await == Some(RoomNotificationMode::Mute) {
        return None;
    }
    let client = room.client();
    if !super::notification_rules::category_allows(
        &client,
        super::notification_rules::Category::Calls,
    )
    .await
    {
        return None;
    }
    let cards = naming::nicknames(&client).await;
    let (title, room_name, room_avatar) = notice_parts(room, &cards, layout).await;
    let caller = super::calls::call_participants(room)
        .into_iter()
        .find(|user| user != room.own_user_id());
    let member = match &caller {
        Some(user) => room.get_member_no_sync(user).await.ok().flatten(),
        None => None,
    };
    let name = caller
        .as_ref()
        .map(|user| naming::user_name_in(&cards, user, member.as_ref()));
    let body = crate::domain::call_notice::notice_body(name.as_deref());
    Some(Notification {
        room_id: room.room_id().to_owned(),
        room_name,
        title,
        body: glib::markup_escape_text(&body).into(),
        kind: NoticeKind::Call { ring: false },
        sender_avatar: if layout.show_sender_avatar {
            member_avatar(member.as_ref()).await
        } else {
            None
        },
        message_image: None,
        room_avatar,
        event_id: None,
        thread_root: None,
        sender: name.unwrap_or_default(),
        sender_id: caller.as_ref().map(ToString::to_string).unwrap_or_default(),
        timestamp_ms: 0,
        content: String::new(),
        emote: false,
    })
}

pub(crate) async fn room_notice(
    room: &Room,
    layout: layout::Layout,
) -> (String, String, Option<Vec<u8>>) {
    let cards = naming::nicknames(&room.client()).await;
    notice_parts(room, &cards, layout).await
}

async fn notice_parts(
    room: &Room,
    cards: &serde_json::Value,
    layout: layout::Layout,
) -> (String, String, Option<Vec<u8>>) {
    let layout = layout::about_the_room(layout);
    let (title, name) = naming::room_heading(room, cards, layout).await;
    let allowed = room.state() != matrix_sdk::RoomState::Invited
        || super::media_preview::invite_avatars_allowed() == Some(true);
    let avatar = if allowed
        && layout::is_showing_room_avatar(room.is_dm(), room.avatar_url().is_some(), layout)
    {
        room_avatar_bytes(room).await
    } else {
        None
    };
    (title, name, avatar)
}

pub(crate) async fn roster_user_name(
    room: &Room,
    user: &UserId,
    member: Option<&RoomMember>,
) -> String {
    let cards = naming::nicknames(&room.client()).await;
    naming::user_name_in(&cards, user, member)
}

// A ring must not also show as a new message.
fn is_ring(event: &AnySyncTimelineEvent) -> bool {
    matches!(
        event,
        AnySyncTimelineEvent::MessageLike(
            AnySyncMessageLikeEvent::CallNotify(_)
                | AnySyncMessageLikeEvent::RtcNotification(_)
                | AnySyncMessageLikeEvent::RtcDecline(_)
        )
    )
}

fn invite_body(inviter: Option<&str>) -> String {
    match inviter {
        Some(name) => gettext("{name} invited you").replace("{name}", name),
        None => gettext("You have an invite"),
    }
}

enum Resolution {
    Message(Message, Raw<AnySyncTimelineEvent>),
    Other(Raw<AnySyncTimelineEvent>),
    Missing,
}

async fn resolve_message(
    room: &Room,
    event: &Raw<AnySyncTimelineEvent>,
    parsed: &AnySyncTimelineEvent,
) -> Resolution {
    if let Some(message) = message_text(parsed) {
        return Resolution::Message(message, event.clone());
    }
    // Other non-message events never yield a body.
    if !is_encrypted(parsed) {
        return Resolution::Missing;
    }
    let wait = KEY_WAITS.try_acquire().ok();
    let attempts = if wait.is_some() { DECRYPT_ATTEMPTS } else { 1 };
    for attempt in 0..attempts {
        if attempt > 0 {
            tokio::time::sleep(DECRYPT_BACKOFF).await;
        }
        // The SDK answers a missing key with `Ok` and an undecryptable event.
        let Some(decrypted) = room
            .decrypt_event(
                event.cast_ref_unchecked::<OriginalSyncRoomEncryptedEvent>(),
                None,
            )
            .await
            .ok()
            .filter(|decrypted| !decrypted.kind.is_utd())
        else {
            continue;
        };
        let raw = decrypted.raw().clone();
        return match raw.deserialize().ok().as_ref().and_then(message_text) {
            Some(message) => Resolution::Message(message, raw),
            None => Resolution::Other(raw),
        };
    }
    Resolution::Missing
}

// The push actions computed from the ciphertext allow every encrypted event, so the push rules
// decide on the decrypted one. A ring has its own call notice.
async fn still_notifies(room: &Room, decrypted: &Raw<AnySyncTimelineEvent>) -> bool {
    if decrypted.deserialize().ok().as_ref().is_some_and(is_ring) {
        return false;
    }
    let actions = room.event_push_actions(decrypted).await.ok().flatten();
    notifies(actions.as_deref())
}

fn notifies(actions: Option<&[Action]>) -> bool {
    actions.is_none_or(|actions| {
        actions
            .iter()
            .any(|action| matches!(action, Action::Notify))
    })
}

async fn highlight_for(room: &Room, event: &Raw<AnySyncTimelineEvent>) -> bool {
    room.event_push_actions(event)
        .await
        .ok()
        .flatten()
        .is_some_and(|actions| actions.iter().any(Action::is_highlight))
}

// Tolerance for a local clock ahead of the server's. A server clock further behind counts live
// events as backlog.
const CLOCK_SLACK_MS: u64 = 60_000;

pub(crate) fn before_start(event_ms: u64, start_ms: u64) -> bool {
    event_ms.saturating_add(CLOCK_SLACK_MS) < start_ms
}

fn is_backlog(ts: MilliSecondsSinceUnixEpoch, session_start: SystemTime) -> bool {
    let start_ms = session_start
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        });
    before_start(u64::from(ts.0), start_ms)
}

/// Sliding sync often has no push actions, so fall back to the push rules. The default rules need
/// an `m.mentions` block that names us.
pub(crate) async fn latest_event_is_highlight(room: &Room) -> bool {
    let LatestEventValue::Remote(event) = room.latest_event() else {
        return false;
    };
    if let Some(actions) = event.push_actions() {
        return actions.iter().any(Action::is_highlight);
    }
    room.event_push_actions(event.raw())
        .await
        .ok()
        .flatten()
        .is_some_and(|actions| actions.iter().any(Action::is_highlight))
}

fn icon_thumbnail() -> MediaFormat {
    MediaFormat::Thumbnail(MediaThumbnailSettings::with_method(
        Method::Crop,
        UInt::from(AVATAR_SIZE),
        UInt::from(AVATAR_SIZE),
    ))
}

// Bounded by `AVATAR_TIMEOUT`: the SDK download is untimed.
async fn member_avatar(member: Option<&RoomMember>) -> Option<Vec<u8>> {
    let member = member?;
    let bytes = tokio::time::timeout(
        AVATAR_TIMEOUT,
        under_media_limiter(|| member.avatar(icon_thumbnail())),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .flatten();
    super::notification_image::usable(bytes).await
}

async fn message_image_bytes(room: &Room, source: MediaSource) -> Option<Vec<u8>> {
    let request = MediaRequestParameters {
        source,
        format: MediaFormat::Thumbnail(MediaThumbnailSettings::new(
            UInt::from(IMAGE_EDGE),
            UInt::from(IMAGE_EDGE),
        )),
    };
    let media = room.client().media();
    let bytes = tokio::time::timeout(
        AVATAR_TIMEOUT,
        under_media_limiter(|| media.get_media_content(&request, true)),
    )
    .await
    .ok()
    .and_then(Result::ok);
    super::notification_image::usable(bytes).await
}

pub(super) async fn room_avatar_bytes(room: &Room) -> Option<Vec<u8>> {
    let bytes = tokio::time::timeout(
        AVATAR_TIMEOUT,
        under_media_limiter(|| naming::room_or_partner_avatar(room, icon_thumbnail())),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .flatten();
    super::notification_image::usable(bytes).await
}

// The markup subset GNOME renders (`<b>`, `<i>`, `<u>`). GNOME Shell escapes `<a href>`, so a link
// becomes its text and the shell links bare URLs.
fn html_to_notif(html: &str) -> String {
    let parsed = crate::support::html::parse(html);
    parsed.sanitize();
    let mut out = String::new();
    for child in parsed.children() {
        notif_node(&child, &mut out);
    }
    out.trim().to_owned()
}

fn notif_node(node: &ruma_html::NodeRef, out: &mut String) {
    use ruma_html::NodeData;
    match node.data() {
        NodeData::Text(text) => out.push_str(&glib::markup_escape_text(&text.borrow())),
        // A spoiler stays hidden on the lock screen too.
        NodeData::Element(element)
            if element
                .attrs
                .borrow()
                .iter()
                .any(|attr| attr.name.local.as_ref() == "data-mx-spoiler") =>
        {
            out.push_str(&glib::markup_escape_text(&gettext("(spoiler)")));
        }
        NodeData::Element(element) => notif_element(node, element.name.local.as_ref(), out),
        NodeData::Document | NodeData::Other => notif_children(node, out),
    }
}

fn notif_element(node: &ruma_html::NodeRef, name: &str, out: &mut String) {
    match name {
        "mx-reply" => {}
        "br" | "p" | "div" | "li" | "blockquote" => {
            notif_children(node, out);
            out.push(' ');
        }
        "b" | "strong" => notif_wrap(node, "b", out),
        "i" | "em" => notif_wrap(node, "i", out),
        "u" => notif_wrap(node, "u", out),
        _ => notif_children(node, out),
    }
}

fn notif_wrap(node: &ruma_html::NodeRef, tag: &str, out: &mut String) {
    out.push('<');
    out.push_str(tag);
    out.push('>');
    notif_children(node, out);
    out.push_str("</");
    out.push_str(tag);
    out.push('>');
}

fn notif_children(node: &ruma_html::NodeRef, out: &mut String) {
    for child in node.children() {
        notif_node(&child, out);
    }
}

// `text` is already markup. With `show_content` false, a generic body keeps the text from the
// notification daemon.
fn notification_body(
    is_dm: bool,
    is_thread: bool,
    sender: &str,
    text: &str,
    show_content: bool,
) -> String {
    if !show_content {
        return glib::markup_escape_text(&gettext("New message")).into();
    }
    let base = if is_dm {
        text.to_owned()
    } else {
        format!("<b>{}</b>: {text}", glib::markup_escape_text(sender))
    };
    if is_thread {
        format!("💬 {base}")
    } else {
        base
    }
}

fn note_body(
    message: Option<&Message>,
    is_dm: bool,
    sender: &str,
    show_content: bool,
    stand_in: &str,
) -> String {
    match message {
        Some(message) if message.emote => notification_body(
            true,
            message.is_thread,
            sender,
            &action_markup(sender, &message_markup(message)),
            show_content,
        ),
        Some(message) => notification_body(
            is_dm,
            message.is_thread,
            sender,
            &message_markup(message),
            show_content,
        ),
        None => notification_body(
            is_dm,
            false,
            sender,
            &glib::markup_escape_text(stand_in),
            show_content,
        ),
    }
}

fn action_markup(sender: &str, text: &str) -> String {
    let lead = crate::domain::action::action_lead(sender);
    format!("<i>{}{text}</i>", glib::markup_escape_text(&lead))
}

struct Message {
    plain: String,
    emote: bool,
    image_source: Option<MediaSource>,
    formatted: Option<String>,
    is_thread: bool,
}

fn message_text(event: &AnySyncTimelineEvent) -> Option<Message> {
    let AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(message)) = event
    else {
        return None;
    };
    let original = message.as_original()?;
    let is_thread = matches!(original.content.relates_to, Some(Relation::Thread(_)));
    let formatted = match &original.content.msgtype {
        MessageType::Text(content) => content.formatted.clone(),
        MessageType::Notice(content) => content.formatted.clone(),
        MessageType::Emote(content) => content.formatted.clone(),
        _ => None,
    }
    .filter(|formatted| formatted.format == MessageFormat::Html)
    .map(|formatted| formatted.body);
    let plain = layout::media_line(&original.content.msgtype)
        .unwrap_or_else(|| original.content.body().to_owned());
    Some(Message {
        plain,
        emote: matches!(original.content.msgtype, MessageType::Emote(_)),
        image_source: super::notification_image::image_source(&original.content.msgtype),
        formatted,
        is_thread,
    })
}

fn message_markup(message: &Message) -> String {
    // The plain body of a spoiler holds its text, so a body too long to parse must not show it.
    if message
        .formatted
        .as_deref()
        .is_some_and(|html| html.len() > NOTIFY_HTML_BYTES && html.contains("data-mx-spoiler"))
    {
        return glib::markup_escape_text(&gettext("(spoiler)")).into();
    }
    if let Some(html) = message
        .formatted
        .as_deref()
        .filter(|html| html.len() <= NOTIFY_HTML_BYTES)
    {
        let markup = html_to_notif(html);
        if !markup.trim().is_empty() {
            return markup;
        }
    }
    let plain = &message.plain;
    let clipped = plain
        .char_indices()
        .nth(NOTIFY_CHARS)
        .map_or(plain.as_str(), |(at, _)| &plain[..at]);
    glib::markup_escape_text(clipped).into()
}

pub(crate) mod layout;
mod naming;

fn is_encrypted(parsed: &AnySyncTimelineEvent) -> bool {
    matches!(
        parsed,
        AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomEncrypted(_))
    )
}

#[cfg(test)]
mod tests;
