use super::*;
use gettextrs::gettext;
use matrix_sdk::ruma::events::room::message::{FormattedBody, MessageFormat};

mod send_state;
pub(crate) use self::send_state::*;

pub(super) fn message_html(message: &Message) -> Option<String> {
    if let MessageType::ServerNotice(content) = message.msgtype() {
        return crate::domain::server_notice::notice_html(content);
    }
    let formatted = match message.msgtype() {
        MessageType::Text(content) => content.formatted.as_ref(),
        MessageType::Notice(content) => content.formatted.as_ref(),
        MessageType::Emote(content) => content.formatted.as_ref(),
        _ => None,
    }?;
    html_of(formatted).map(str::to_owned)
}

pub(crate) fn typed_message(msgtype: &MessageType, text: String) -> Option<TypedMessage> {
    match msgtype {
        MessageType::Text(_) => Some(TypedMessage::Text(text)),
        MessageType::Emote(_) => Some(TypedMessage::Emote(text)),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TypedMessage {
    Text(String),
    Emote(String),
}

pub(super) fn attachment_line(message: &Message) -> Option<(String, Option<String>)> {
    let lead = |icon, name, info: Option<UInt>| attachment_label(icon, name, info);
    let (lead, formatted) = match message.msgtype() {
        MessageType::Image(content) => (String::new(), content.formatted_caption()),
        MessageType::File(content) => (
            lead(
                "📎",
                content.filename(),
                content.info.as_ref().and_then(|i| i.size),
            ),
            content.formatted_caption(),
        ),
        MessageType::Video(content) => (
            lead(
                "🎞",
                content.filename(),
                content.info.as_ref().and_then(|i| i.size),
            ),
            content.formatted_caption(),
        ),
        MessageType::Audio(content) => (
            lead(
                "🎵",
                content.filename(),
                content.info.as_ref().and_then(|i| i.size),
            ),
            content.formatted_caption(),
        ),
        _ => return None,
    };
    Some((lead, formatted.and_then(html_of).map(str::to_owned)))
}

fn html_of(formatted: &FormattedBody) -> Option<&str> {
    (formatted.format == MessageFormat::Html).then_some(formatted.body.as_str())
}

pub(super) fn message_display_body(message: &Message) -> String {
    let caption =
        |caption: Option<&str>, name: &str| crate::matrix::attachment_caption(caption, name);
    match message.msgtype() {
        MessageType::Image(content) => caption(content.caption(), content.filename())
            .unwrap_or_else(|| format!("🖼 {}", crate::support::chars::visible(content.filename()))),
        MessageType::File(content) => captioned(
            attachment_label(
                "📎",
                content.filename(),
                content.info.as_ref().and_then(|i| i.size),
            ),
            caption(content.caption(), content.filename()),
        ),
        MessageType::Video(content) => captioned(
            attachment_label(
                "🎞",
                content.filename(),
                content.info.as_ref().and_then(|i| i.size),
            ),
            caption(content.caption(), content.filename()),
        ),
        MessageType::Audio(content) => captioned(
            attachment_label(
                "🎵",
                content.filename(),
                content.info.as_ref().and_then(|i| i.size),
            ),
            caption(content.caption(), content.filename()),
        ),
        // This shows no map: loading a tile would send a request to a third party.
        MessageType::Location(content) => {
            let name = content.body.trim();
            if name.is_empty() {
                format!("📍 {}", gettext("A place"))
            } else {
                format!("📍 {name}")
            }
        }
        _ => message.body().to_owned(),
    }
}

pub(crate) fn location_uri(content: &TimelineItemContent) -> String {
    let Some(message) = content.as_message() else {
        return String::new();
    };
    match message.msgtype() {
        MessageType::Location(location) => location.geo_uri.clone(),
        _ => String::new(),
    }
}

/// Outer `None` for a message that isn't an attachment, inner `None` when the sender gave no
/// caption or repeated the file name.
#[expect(
    clippy::option_option,
    reason = "not an attachment and no caption differ"
)]
pub(super) fn attachment_caption_of(message: &Message) -> Option<Option<String>> {
    let caption =
        |caption: Option<&str>, name: &str| crate::matrix::attachment_caption(caption, name);
    match message.msgtype() {
        MessageType::Image(content) => Some(caption(content.caption(), content.filename())),
        MessageType::File(content) => Some(caption(content.caption(), content.filename())),
        MessageType::Video(content) => Some(caption(content.caption(), content.filename())),
        MessageType::Audio(content) => Some(caption(content.caption(), content.filename())),
        _ => None,
    }
}

#[expect(
    clippy::option_option,
    reason = "not an attachment and no caption differ"
)]
pub(super) fn copy_text_for(attachment: Option<Option<String>>, display: &str) -> Option<String> {
    match attachment {
        Some(caption) => caption,
        None => (!display.trim().is_empty()).then(|| display.to_owned()),
    }
}

pub(super) fn captioned(label: String, caption: Option<String>) -> String {
    match caption {
        Some(caption) => format!("{label}\n{caption}"),
        None => label,
    }
}

/// Text-reversing marks such as U+202E are stripped from the name, as the sender chose it.
pub(super) fn attachment_label(icon: &str, name: &str, size: Option<UInt>) -> String {
    let name = crate::support::chars::visible(name);
    match size {
        Some(size) => format!("{icon} {name} ({})", format_size(u64::from(size))),
        None => format!("{icon} {name}"),
    }
}

pub(super) use crate::matrix::format_size;

const QUOTE_NAME_CHARS: usize = 100;
const QUOTE_TEXT_CHARS: usize = 500;

pub(super) fn cut(text: String, limit: usize) -> String {
    use unicode_segmentation::UnicodeSegmentation as _;
    // One grapheme can hold any number of combining marks. Bound the scan in characters too.
    if let Some((at, _)) = text.char_indices().nth(limit.saturating_mul(8)) {
        let head = &text[..at];
        let end = head
            .grapheme_indices(true)
            .nth(limit)
            .map_or(head.len(), |(end, _)| end);
        return format!("{}…", head[..end].trim_end());
    }
    match text.grapheme_indices(true).nth(limit) {
        Some((at, _)) => format!("{}…", text[..at].trim_end()),
        None => text,
    }
}

/// Cuts the name before adding the ambiguity mark, so a cut never hides the sender's user ID.
pub(super) fn quote_sender(name: String, ambiguous: bool, user_id: &str, limit: usize) -> String {
    let ambiguous = ambiguous && name != user_id;
    crate::matrix::mark_ambiguous(cut(name, limit), ambiguous, user_id)
}

pub(super) fn reply_quote(content: &TimelineItemContent) -> Option<String> {
    let details = content.in_reply_to()?;
    let TimelineDetails::Ready(embedded) = &details.event else {
        return None;
    };
    let sender = match &embedded.sender_profile {
        TimelineDetails::Ready(profile) => {
            match crate::matrix::shown_name(profile.display_name.as_deref()) {
                Some(name) => quote_sender(
                    name,
                    profile.display_name_ambiguous,
                    embedded.sender.as_str(),
                    QUOTE_NAME_CHARS,
                ),
                None => embedded.sender.localpart().to_owned(),
            }
        }
        _ => embedded.sender.localpart().to_owned(),
    };
    let preview = cut(
        crate::matrix::content_preview(&embedded.content),
        QUOTE_TEXT_CHARS,
    );
    if crate::matrix::is_action(&embedded.content) {
        let action = crate::domain::action::action_text(&sender, &preview);
        return Some(format!(
            "↩ {}",
            crate::models::markup::linkify_or_escape(&action)
        ));
    }
    let shown = embedded
        .content
        .as_message()
        .and_then(message_html)
        .map(|html| crate::models::markup::one_line(&crate::models::markup::reply_to_pango(&html)))
        .filter(|markup| !markup.is_empty())
        .unwrap_or_else(|| crate::models::markup::linkify_or_escape(&preview));
    Some(format!("↩ {}: {shown}", glib::markup_escape_text(&sender)))
}

pub(super) fn utd_why(message: &EncryptedMessage) -> crate::domain::undecryptable::Why {
    why_of(message.utd_cause())
}

pub(super) fn why_of(
    cause: Option<matrix_sdk_base::crypto::types::events::UtdCause>,
) -> crate::domain::undecryptable::Why {
    use crate::domain::undecryptable::Why;
    use matrix_sdk_base::crypto::types::events::UtdCause;
    let Some(cause) = cause else {
        return Why::Waiting;
    };
    match cause {
        UtdCause::Unknown => Why::Waiting,
        UtdCause::Malformed => Why::Damaged,
        UtdCause::SentBeforeWeJoined => Why::BeforeYouJoined,
        UtdCause::VerificationViolation => Why::SenderIdentityChanged,
        UtdCause::UnsignedDevice | UtdCause::UnknownDevice => Why::SenderDeviceUnverified,
        UtdCause::HistoricalMessageAndBackupIsDisabled => Why::BackupOff,
        UtdCause::WithheldForUnverifiedOrInsecureDevice
        | UtdCause::HistoricalMessageAndDeviceIsUnverified => Why::VerifyThisDevice,
        UtdCause::WithheldBySender => Why::Withheld,
    }
}

pub(super) fn utd_help(content: &TimelineItemContent) -> String {
    let TimelineItemContent::MsgLike(msglike) = content else {
        return String::new();
    };
    match &msglike.kind {
        MsgLikeKind::UnableToDecrypt(message) => {
            crate::domain::undecryptable::help(utd_why(message)).unwrap_or_default()
        }
        _ => String::new(),
    }
}

pub(super) fn utd_session_id(content: &TimelineItemContent) -> Option<String> {
    let TimelineItemContent::MsgLike(msglike) = content else {
        return None;
    };
    match &msglike.kind {
        MsgLikeKind::UnableToDecrypt(EncryptedMessage::MegolmV1AesSha2 { session_id, .. }) => {
            Some(session_id.clone())
        }
        _ => None,
    }
}

pub(super) fn classify_content(content: &TimelineItemContent, sender: &str) -> (ItemKind, String) {
    let type_str = content.event_type_str().unwrap_or_default();
    match content {
        TimelineItemContent::MsgLike(msglike) => match &msglike.kind {
            MsgLikeKind::Message(message) => (ItemKind::Message, message_display_body(message)),
            MsgLikeKind::Sticker(sticker) => {
                let body = sticker.content().body.clone();
                let body = if body.trim().is_empty() {
                    gettext("Sticker")
                } else {
                    body
                };
                (ItemKind::Message, body)
            }
            MsgLikeKind::Poll(poll) => {
                let question = poll.results().question.trim().to_owned();
                let question = if question.is_empty() {
                    gettext("Poll")
                } else {
                    question
                };
                (ItemKind::Poll, question)
            }
            MsgLikeKind::Redacted => (
                ItemKind::Redacted,
                super::redaction::deleted_line(None, None),
            ),
            MsgLikeKind::UnableToDecrypt(message) => (
                ItemKind::UnableToDecrypt,
                crate::domain::undecryptable::line(utd_why(message)),
            ),
            MsgLikeKind::Other(_) => (ItemKind::Technical, unsupported_text()),
            MsgLikeKind::LiveLocation(_) => (
                ItemKind::State,
                gettext("{name} shared a live location").replace("{name}", sender),
            ),
        },
        TimelineItemContent::MembershipChange(change) => {
            // A moderator sends a ban or a removal. Name the subject, and leave the sender out.
            let name =
                membership_subject(change.display_name().as_deref(), change.user_id().as_str());
            let reason = membership_reason(change);
            match change
                .change()
                .and_then(|c| membership_change_text(c, &name, Some(sender), reason.as_deref()))
            {
                Some(text) => (ItemKind::State, text),
                None => (ItemKind::Other, String::new()),
            }
        }
        TimelineItemContent::ProfileChange(change) => {
            match profile_change_text(
                sender,
                change.displayname_change().is_some(),
                change.avatar_url_change().is_some(),
            ) {
                Some(text) => (ItemKind::State, text),
                None => (ItemKind::Other, String::new()),
            }
        }
        TimelineItemContent::OtherState(_) => {
            if is_standard_type(&type_str) {
                let text = super::state_line::state_line(content, sender)
                    .map_or_else(|| other_state_text(&type_str, sender), |line| line.text);
                (ItemKind::State, text)
            } else {
                (ItemKind::Technical, unsupported_text())
            }
        }
        TimelineItemContent::FailedToParseMessageLike { .. }
        | TimelineItemContent::FailedToParseState { .. } => {
            (ItemKind::Technical, unsupported_text())
        }
        TimelineItemContent::CallInvite | TimelineItemContent::RtcNotification { .. } => (
            ItemKind::State,
            gettext("{name} started a call").replace("{name}", sender),
        ),
    }
}

pub(super) fn is_standard_type(event_type: &str) -> bool {
    event_type.starts_with("m.")
}

pub(super) fn unsupported_text() -> String {
    gettext("Unsupported room event.")
}

pub(crate) fn collapse_kind(kind: ItemKind, collapse_room_events: bool) -> ItemKind {
    if collapse_room_events && kind == ItemKind::State {
        ItemKind::Technical
    } else {
        kind
    }
}

pub(crate) mod room_event {
    pub(crate) const NONE: u8 = 0;
    pub(crate) const JOINED: u8 = 1;
    pub(crate) const LEFT: u8 = 2;
    pub(crate) const INVITED: u8 = 3;
    pub(crate) const BANNED: u8 = 4;
    pub(crate) const PROFILE: u8 = 5;
    pub(crate) const OTHER: u8 = 6;
}

#[expect(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RoomEventChoices {
    pub joins: bool,
    pub leaves: bool,
    pub invites: bool,
    pub bans: bool,
    pub profiles: bool,
    pub others: bool,
}

impl RoomEventChoices {
    pub(crate) const CLASSES: [u8; 6] = [
        room_event::JOINED,
        room_event::LEFT,
        room_event::INVITED,
        room_event::BANNED,
        room_event::PROFILE,
        room_event::OTHER,
    ];

    pub(crate) const fn from_array(shown: [bool; 6]) -> Self {
        let [joins, leaves, invites, bans, profiles, others] = shown;
        Self {
            joins,
            leaves,
            invites,
            bans,
            profiles,
            others,
        }
    }

    pub(crate) const fn to_array(self) -> [bool; 6] {
        [
            self.joins,
            self.leaves,
            self.invites,
            self.bans,
            self.profiles,
            self.others,
        ]
    }

    pub(crate) fn displays_class(self, class: u8) -> bool {
        match class {
            room_event::JOINED => self.joins,
            room_event::LEFT => self.leaves,
            room_event::INVITED => self.invites,
            room_event::BANNED => self.bans,
            room_event::PROFILE => self.profiles,
            room_event::OTHER => self.others,
            _ => true,
        }
    }
}

/// The SDK's `RoomMembershipChange` compares the state before and after, which tells a join from a
/// name change.
pub(crate) fn room_event_class(content: &TimelineItemContent) -> u8 {
    use matrix_sdk_ui::timeline::MembershipChange as Change;
    match content {
        TimelineItemContent::MembershipChange(change) => match change.change() {
            Some(Change::Joined) => room_event::JOINED,
            Some(Change::Left | Change::Kicked | Change::KickedAndBanned) => room_event::LEFT,
            Some(Change::Invited | Change::Knocked | Change::InvitationAccepted) => {
                room_event::INVITED
            }
            Some(Change::Banned | Change::Unbanned) => room_event::BANNED,
            _ => room_event::OTHER,
        },
        TimelineItemContent::ProfileChange(_) => room_event::PROFILE,
        TimelineItemContent::OtherState(_) => room_event::OTHER,
        // A `{}` sticker pack, which the SDK fails to parse, still reads as a room change.
        TimelineItemContent::FailedToParseState { event_type, .. }
            if is_standard_type(&event_type.to_string()) =>
        {
            room_event::OTHER
        }
        _ => room_event::NONE,
    }
}

pub(crate) fn row_visible(
    kind: ItemKind,
    class: u8,
    show_technical: bool,
    choices: RoomEventChoices,
) -> bool {
    match kind {
        ItemKind::Other => false,
        ItemKind::Technical => show_technical || choices.displays_class(class),
        _ => true,
    }
}

/// A ban has no display name. The fallback is the user ID and never the sender, who is the
/// moderator.
pub(super) fn membership_subject(display_name: Option<&str>, user_id: &str) -> String {
    crate::matrix::shown_name(display_name)
        .map_or_else(|| user_id.to_owned(), |name| name.trim().to_owned())
}

pub(super) fn state_subject(
    membership_subject: Option<(&str, &str)>,
    sender: &str,
    sender_id: &str,
) -> (String, String) {
    match membership_subject {
        Some((name, id)) => (name.to_owned(), id.to_owned()),
        None => (sender.to_owned(), sender_id.to_owned()),
    }
}

pub(super) fn membership_subject_of(content: &TimelineItemContent) -> Option<(String, String)> {
    match content {
        TimelineItemContent::MembershipChange(change) => Some((
            membership_subject(change.display_name().as_deref(), change.user_id().as_str()),
            change.user_id().to_string(),
        )),
        _ => None,
    }
}

fn membership_reason(change: &matrix_sdk_ui::timeline::RoomMembershipChange) -> Option<String> {
    use matrix_sdk::ruma::events::StateEventContentChange as Change;
    match change.content() {
        Change::Original { content, .. } => content.reason.clone(),
        Change::Redacted(_) => None,
    }
}

pub(super) fn membership_change_text(
    change: MembershipChange,
    name: &str,
    actor: Option<&str>,
    reason: Option<&str>,
) -> Option<String> {
    use crate::domain::membership_line::{sentence, Transition as T};
    let transition = match change {
        MembershipChange::Joined => T::Joined,
        MembershipChange::Left => T::Left,
        MembershipChange::Banned => T::Banned,
        MembershipChange::Unbanned => T::Unbanned,
        MembershipChange::Kicked => T::Removed,
        MembershipChange::Invited => T::Invited,
        MembershipChange::KickedAndBanned => T::RemovedAndBanned,
        MembershipChange::InvitationAccepted => T::InviteAccepted,
        MembershipChange::InvitationRejected => T::InviteDeclined,
        MembershipChange::InvitationRevoked => T::InviteCanceled,
        MembershipChange::Knocked => T::Knocked,
        MembershipChange::KnockAccepted => T::KnockAccepted,
        MembershipChange::KnockRetracted => T::KnockWithdrawn,
        MembershipChange::KnockDenied => T::KnockDeclined,
        MembershipChange::None | MembershipChange::Error | MembershipChange::NotImplemented => {
            return Option::None
        }
    };
    let actor = actor.filter(|actor| *actor != name);
    Some(sentence(transition, name, actor, reason))
}

pub(super) fn profile_change_text(
    name: &str,
    display_name_changed: bool,
    avatar_changed: bool,
) -> Option<String> {
    let sentence = match (display_name_changed, avatar_changed) {
        (true, true) => gettext("{name} changed their display name and picture"),
        (true, false) => gettext("{name} changed their display name"),
        (false, true) => gettext("{name} changed their picture"),
        (false, false) => return None,
    };
    Some(sentence.replace("{name}", name))
}

pub(super) use crate::domain::state_change::general_line as other_state_text;

pub(super) fn format_time(ts: matrix_sdk::ruma::MilliSecondsSinceUnixEpoch) -> String {
    crate::support::time::format_ms(u64::from(ts.0), crate::support::time::hour_minute())
}

pub(super) fn format_date(ts: matrix_sdk::ruma::MilliSecondsSinceUnixEpoch) -> String {
    crate::support::time::format_ms(u64::from(ts.0), "%e %B %Y")
}

/// A link with no scheme or to `matrix.to` is skipped, so a bare domain requests no preview.
pub(crate) fn first_http_url(text: &str) -> Option<String> {
    crate::models::markup::find_links(text)
        .into_iter()
        .find_map(|found| {
            let written = text.get(found.start..found.end)?;
            let url = url::Url::parse(written).ok()?;
            (matches!(url.scheme(), "http" | "https") && url.host_str() != Some("matrix.to"))
                .then(|| url.into())
        })
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum VideoLink {
    Direct(String),
    Site(String),
}

pub(crate) fn detect_video_link(text: &str) -> Option<VideoLink> {
    let raw = first_http_url(text)?;
    let url = url::Url::parse(&raw).ok()?;
    if is_direct_video_path(url.path()) {
        return Some(VideoLink::Direct(raw));
    }
    if url.host_str().is_some_and(is_video_site) {
        return Some(VideoLink::Site(raw));
    }
    None
}

fn is_direct_video_path(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    [".mp4", ".webm", ".mov", ".m4v", ".ogv"]
        .iter()
        .any(|ext| path.ends_with(ext))
}

fn is_video_site(host: &str) -> bool {
    let host = host.strip_prefix("www.").unwrap_or(host);
    matches!(
        host,
        "youtube.com" | "m.youtube.com" | "youtu.be" | "vimeo.com" | "player.vimeo.com"
    )
}

pub(crate) fn video_site_label(url: &str) -> String {
    let host = url::Url::parse(url)
        .ok()
        .and_then(|u| {
            u.host_str()
                .map(|h| h.strip_prefix("www.").unwrap_or(h).to_owned())
        })
        .unwrap_or_default();
    match host.as_str() {
        "youtube.com" | "m.youtube.com" | "youtu.be" => gettext("Watch on YouTube"),
        "vimeo.com" | "player.vimeo.com" => gettext("Watch on Vimeo"),
        _ => gettext("Open video"),
    }
}

/// The thumbnail request reveals the user's IP address to the video site. It needs
/// [`crate::settings::VIDEO_THUMBNAILS_DIRECT`].
pub(crate) fn video_thumbnail_url(url: &str) -> Option<String> {
    crate::domain::video_site::site_video(url)?.thumbnail()
}
