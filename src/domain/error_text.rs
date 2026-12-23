use gettextrs::gettext;
use matrix_sdk::ruma::api::error::{ErrorCode, ErrorKind, RetryAfter};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reason {
    Forbidden,
    // Seconds to wait, if the homeserver said.
    RateLimited(Option<u32>),
    NotFound,
    TooLarge,
    SignedOut,
    Offline,
    /// The refused request was a read before the change.
    ReadRefused,
    Locked,
    Suspended,
    /// Breve didn't remove the image details and didn't send the image.
    PictureDetails,
    Unsupported,
    ServerFull,
    Deactivated,
    RoomVersion,
    NoGuests,
    JoinNotApproved,
    NoticeRoom,
}

impl Reason {
    pub(crate) fn words(self) -> String {
        match self {
            Self::Forbidden => gettext("You don't have permission to do this."),
            Self::RateLimited(wait) => rate_limited_words(wait),
            Self::NotFound => gettext("The homeserver can't find it."),
            Self::TooLarge => gettext("Too large for the homeserver."),
            Self::SignedOut => gettext("You were signed out. Sign in again."),
            Self::Offline => {
                gettext("The homeserver didn't answer. Make sure you have a network connection.")
            }
            Self::ReadRefused => gettext(
                "The homeserver didn't return the room's current state, so the change wasn't \
                 sent.",
            ),
            Self::Locked => {
                gettext("Your homeserver administrator locked your account. Ask them to unlock it.")
            }
            Self::PictureDetails => gettext(
                "Couldn't remove details from this picture, so it wasn't sent. To send it as is, \
                 turn off Remove picture details in Settings.",
            ),
            Self::Unsupported => gettext("Your homeserver doesn't support this."),
            Self::Suspended => gettext(
                "Your homeserver administrator suspended your account. You can't send messages \
                 until the suspension is lifted.",
            ),
            Self::ServerFull => {
                gettext("Your homeserver has reached a resource limit. Contact its administrator.")
            }
            Self::Deactivated => gettext("This account has been deactivated."),
            Self::RoomVersion => gettext("Your homeserver doesn't support this room's version."),
            Self::NoGuests => gettext("This room doesn't allow guest access."),
            Self::JoinNotApproved => gettext(
                "None of this room's homeservers could check that you're allowed to join. Try \
                 again later.",
            ),
            Self::NoticeRoom => gettext("You can't leave the Server Notices room."),
        }
    }
}

fn rate_limited_words(wait: Option<u32>) -> String {
    use crate::support::i18n::ngettext;
    match wait {
        None => gettext("Too many requests to the homeserver. Try again in a minute."),
        Some(seconds) if seconds <= 90 => ngettext(
            "Too many requests to the homeserver. Try again in {n} second.",
            "Too many requests to the homeserver. Try again in {n} seconds.",
            seconds,
        ),
        Some(seconds) if seconds > 3600 => {
            gettext("Too many requests to the homeserver. Try again later.")
        }
        Some(seconds) => ngettext(
            "Too many requests to the homeserver. Try again in {n} minute.",
            "Too many requests to the homeserver. Try again in {n} minutes.",
            seconds.div_ceil(60),
        ),
    }
}

// Rounded up, so a short wait never reads as zero.
fn wait_of(retry: Option<&RetryAfter>) -> Option<u32> {
    let wait = match retry? {
        RetryAfter::Delay(delay) => *delay,
        RetryAfter::DateTime(at) => at
            .duration_since(std::time::SystemTime::now())
            .unwrap_or_default(),
    };
    let seconds = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
    Some(u32::try_from(seconds.max(1)).unwrap_or(u32::MAX))
}

fn of_code(code: &ErrorCode) -> Option<Reason> {
    Some(match code {
        ErrorCode::Forbidden => Reason::Forbidden,
        ErrorCode::LimitExceeded => Reason::RateLimited(None),
        ErrorCode::NotFound => Reason::NotFound,
        ErrorCode::TooLarge => Reason::TooLarge,
        ErrorCode::UnknownToken => Reason::SignedOut,
        ErrorCode::UserLocked => Reason::Locked,
        ErrorCode::UserSuspended => Reason::Suspended,
        ErrorCode::Unrecognized => Reason::Unsupported,
        ErrorCode::ResourceLimitExceeded => Reason::ServerFull,
        ErrorCode::UserDeactivated => Reason::Deactivated,
        ErrorCode::UnsupportedRoomVersion | ErrorCode::IncompatibleRoomVersion => {
            Reason::RoomVersion
        }
        ErrorCode::GuestAccessForbidden => Reason::NoGuests,
        ErrorCode::UnableToAuthorizeJoin | ErrorCode::UnableToGrantJoin => Reason::JoinNotApproved,
        ErrorCode::CannotLeaveServerNoticeRoom => Reason::NoticeRoom,
        _ => return None,
    })
}

fn of_kind(kind: &ErrorKind) -> Option<Reason> {
    match kind {
        ErrorKind::LimitExceeded(data) => {
            Some(Reason::RateLimited(wait_of(data.retry_after.as_ref())))
        }
        other => of_code(&other.errcode()),
    }
}

fn of_http(error: &matrix_sdk::HttpError) -> Option<Reason> {
    if let Some(kind) = error.client_api_error_kind() {
        return of_kind(kind);
    }
    match error {
        matrix_sdk::HttpError::Reqwest(error) if error.is_connect() || error.is_timeout() => {
            Some(Reason::Offline)
        }
        _ => None,
    }
}

pub(crate) fn of_error(error: &(dyn std::error::Error + 'static)) -> Option<Reason> {
    let mut next = Some(error);
    while let Some(error) = next {
        if let Some(error) = error.downcast_ref::<matrix_sdk::Error>() {
            return of_sdk(error);
        }
        // `source` skips the error that a transparent error wraps.
        if let Some(matrix_sdk_ui::timeline::Error::EventCacheError(cache)) =
            error.downcast_ref::<matrix_sdk_ui::timeline::Error>()
        {
            if let Some(reason) = of_cache(cache) {
                return Some(reason);
            }
        }
        if let Some(cache) = error.downcast_ref::<matrix_sdk::event_cache::EventCacheError>() {
            if let Some(reason) = of_cache(cache) {
                return Some(reason);
            }
        }
        if let Some(paginator) = error.downcast_ref::<matrix_sdk::paginators::PaginatorError>() {
            return of_paginator(paginator);
        }
        if let Some(http) = error.downcast_ref::<matrix_sdk::HttpError>() {
            return of_http(http);
        }
        // `source` skips the request error that a transparent error wraps.
        if let Some(crate::matrix::RawReadError::Http(http)) =
            error.downcast_ref::<crate::matrix::RawReadError>()
        {
            return of_http(http);
        }
        next = error.source();
    }
    None
}

fn of_sdk(error: &matrix_sdk::Error) -> Option<Reason> {
    if let matrix_sdk::Error::Http(http) = error {
        return of_http(http);
    }
    error.client_api_error_kind().and_then(of_kind)
}

fn of_cache(error: &matrix_sdk::event_cache::EventCacheError) -> Option<Reason> {
    use matrix_sdk::event_cache::EventCacheError as Cache;
    match error {
        Cache::PaginationError(sdk) => of_sdk(sdk),
        Cache::InitialPaginationError(paginator) => of_paginator(paginator),
        _ => None,
    }
}

fn of_paginator(error: &matrix_sdk::paginators::PaginatorError) -> Option<Reason> {
    use matrix_sdk::paginators::PaginatorError as Paginator;
    match error {
        Paginator::EventNotFound(_) => Some(Reason::NotFound),
        Paginator::SdkError(sdk) => of_sdk(sdk),
        Paginator::InvalidPreviousState { .. } => None,
    }
}

pub(crate) fn reason_of(error: &(dyn std::error::Error + 'static)) -> String {
    let text = error.to_string();
    match of_error(error) {
        Some(found) => sentence(Some(found), &text).unwrap_or_default(),
        None => reason(&text),
    }
}

fn sentence(reason: Option<Reason>, text: &str) -> Option<String> {
    let said = matches!(reason, None | Some(Reason::Forbidden))
        .then(|| server_words(text))
        .flatten();
    match (reason.map(Reason::words), said) {
        (Some(words), Some(said)) => Some(format!("{words} {said}")),
        (words, said) => words.or(said),
    }
}

pub(crate) fn server_words(text: &str) -> Option<String> {
    let said = said_in(text)?;
    Some(gettext("The homeserver said: “{said}”").replace("{said}", &said))
}

// Leaves out web addresses and room and event IDs. Under three words is a bare code name.
fn said_in(error: &str) -> Option<String> {
    let rest = &error[code_at(error)?..];
    let close = rest.find(']')?;
    if !rest[..close]
        .chars()
        .all(|c| c.is_ascii_uppercase() || c == '_')
    {
        return None;
    }
    let line = crate::support::chars::byte_prefix(rest[close + 1..].lines().next()?, 1024);
    let line = crate::support::chars::visible(line);
    let words: Vec<&str> = line.split_whitespace().collect();
    if words.len() < 3 {
        return None;
    }
    let said = redact_urls(&words.join(" "));
    Some(crate::support::chars::clip_text(&said, 160).into_owned())
}

// An ID is ASCII: 40 characters (room version 12), or a local part and a server part with a dot, or
// a local part of 8 or more ("$5:00" stays).
fn id_name(word: &str) -> Option<&'static str> {
    let (at, sigil) = word.char_indices().find(|&(at, c)| {
        matches!(c, '!' | '$')
            && word[..at]
                .chars()
                .next_back()
                .is_none_or(|b| !b.is_alphanumeric())
    })?;
    let body = word[at + 1..].trim_end_matches(|c: char| !c.is_alphanumeric());
    let id = body.is_ascii()
        && (body.len() >= 40
            || body.split_once(':').is_some_and(|(local, server)| {
                !local.is_empty() && (server.contains('.') || local.len() >= 8)
            }));
    match sigil {
        '!' if id => Some("a room"),
        '$' if id => Some("an event"),
        _ => None,
    }
}

/// An `M_` inside a request URL (a room ID, say) isn't a code.
pub(crate) fn code_in(error: &str) -> Option<ErrorCode> {
    let at = code_at(error)?;
    let code: String = error[at..]
        .chars()
        .take_while(|c| c.is_ascii_uppercase() || *c == '_')
        .collect();
    Some(ErrorCode::from(code.as_str()))
}

fn code_at(error: &str) -> Option<usize> {
    error.match_indices("M_").map(|(at, _)| at).find(|&at| {
        error[..at]
            .chars()
            .next_back()
            .is_none_or(|before| before.is_whitespace() || matches!(before, '[' | '"' | '\''))
    })
}

// The free text of a server answer is never taken for a network failure.
pub(crate) fn reason_in(error: &str) -> Option<Reason> {
    match code_in(error) {
        Some(code) => of_code(&code),
        None => offline(error).then_some(Reason::Offline),
    }
}

pub(crate) fn known_reason(error: &str) -> Option<String> {
    reason_in(error).and_then(|found| sentence(Some(found), error))
}

pub(crate) fn reason(error: &str) -> String {
    known_reason(error).unwrap_or_else(|| {
        let general = gettext("The homeserver didn't accept it.");
        match sentence(None, error) {
            Some(said) => format!("{general} {said}"),
            None => general,
        }
    })
}

// Matches the phrases of reqwest and of `support::net::describe`.
fn offline(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    [
        "error sending request",
        "connection refused",
        "connection reset",
        "connection closed",
        "timed out",
        "dns error",
        "did not answer in time",
        "could not connect",
        "the request to the service failed",
    ]
    .iter()
    .any(|sign| error.contains(sign))
}

/// Code that shows an error to the user returns this, as a `Result<_, String>` loses the
/// reason.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Failure {
    pub(crate) text: String,
    pub(crate) reason: Option<Reason>,
}

impl Failure {
    /// A refusal becomes [`Reason::ReadRefused`], as the homeserver didn't refuse the change.
    pub(crate) fn into_read(self) -> Self {
        match self.reason {
            Some(Reason::Forbidden) => Self {
                reason: Some(Reason::ReadRefused),
                ..self
            },
            _ => self,
        }
    }

    pub(crate) fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            reason: None,
        }
    }

    pub(crate) fn words(&self) -> Option<String> {
        sentence(self.reason.or_else(|| reason_in(&self.text)), &self.text)
    }

    /// `head` has no full stop.
    pub(crate) fn after(&self, head: &str) -> String {
        match self.words() {
            Some(reason) => format!("{head}. {reason}"),
            None => head.to_owned(),
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

impl<E: std::error::Error + 'static> From<E> for Failure {
    fn from(error: E) -> Self {
        Self {
            reason: of_error(&error),
            text: safe_text(&error),
        }
    }
}

// The text goes in a Details expander and must contain nothing private. A request URL can hold a
// query, a key or a room.
fn safe_text(error: &(dyn std::error::Error + 'static)) -> String {
    use crate::support::net::{describe, describe_http, describe_sdk};
    if let Some(error) = error.downcast_ref::<matrix_sdk::Error>() {
        return redact_urls(&describe_sdk(error));
    }
    if let Some(error) = error.downcast_ref::<matrix_sdk::HttpError>() {
        return redact_urls(&describe_http(error));
    }
    if let Some(error) = error.downcast_ref::<reqwest::Error>() {
        return describe(error);
    }
    redact_urls(&error.to_string())
}

// A URL is a word with a scheme (any case, inside quotes or brackets) or a Matrix path. Room and
// event IDs go too.
pub(crate) fn redact_urls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if word.contains("://") || word.contains("/_matrix/") {
            out.push_str("an address");
        } else if let Some(name) = id_name(word) {
            out.push_str(name);
        } else {
            out.push_str(word);
        }
        word.clear();
    };
    for c in text.chars() {
        if c.is_whitespace() {
            flush(&mut word, &mut out);
            out.push(c);
        } else {
            word.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // A members error carries the text of `support::net::describe`, and a reset connection
    // falls to its last phrase.
    #[test]
    fn transport_phrases_read_as_offline() {
        for text in [
            "failed to load room members: the request to the service failed",
            "failed to load room members: could not connect to the service",
            "failed to load room members: the service did not answer in time",
        ] {
            assert_eq!(reason_in(text), Some(Reason::Offline), "{text}");
        }
    }

    #[test]
    fn unrecognized_request_not_supported() {
        assert_eq!(of_code(&ErrorCode::Unrecognized), Some(Reason::Unsupported));
        let words = reason("[404 / M_UNRECOGNIZED] Unrecognized request");
        assert!(words.contains("doesn't support"), "{words}");
        assert_ne!(words, reason("[500 / M_UNKNOWN] Internal"));
    }

    #[tokio::test]
    async fn failure_text_hides_request_address() {
        let error = reqwest::Client::new()
            .get("http://127.0.0.1:1/_matrix/media/v3/preview_url?url=https://private.example/doc")
            .send()
            .await
            .expect_err("nothing listens on port 1");
        let sdk = matrix_sdk::Error::Http(Box::new(matrix_sdk::HttpError::Reqwest(error)));
        let failure = Failure::from(sdk);
        assert!(
            !failure.text.contains("private.example"),
            "{}",
            failure.text
        );
        assert!(!failure.text.contains("127.0.0.1"), "{}", failure.text);
        assert_eq!(failure.reason, Some(Reason::Offline));
    }

    #[test]
    fn each_address_form_is_cut() {
        for text in [
            "failed: url=https://h.example/p?k=1",
            r#"{"url":"https://h.example/p"}"#,
            "at [https://h.example/p]",
            "line one\nHTTPS://H.EXAMPLE/P",
            "media mxc://h.example/abc did not load",
            "GET /_matrix/client/v3/profile/@u:h.example failed",
        ] {
            let cut = redact_urls(text);
            assert!(
                !cut.to_ascii_lowercase().contains("h.example"),
                "{text} -> {cut}"
            );
        }
        assert_eq!(
            redact_urls("[403 / M_FORBIDDEN] no"),
            "[403 / M_FORBIDDEN] no"
        );
        assert_eq!(
            redact_urls("no event $e:h.example in\n!r:h.example"),
            "no event an event in\na room"
        );
    }

    #[test]
    fn other_failure_text_drops_urls() {
        let error = std::io::Error::other("fetch of https://private.example/doc?k=1 failed");
        let failure = Failure::from(error);
        assert!(
            !failure.text.contains("private.example"),
            "{}",
            failure.text
        );
        assert!(failure.text.contains("failed"));
    }

    #[test]
    fn only_refusal_becomes_read_refused() {
        let refused = Failure {
            text: "no".to_owned(),
            reason: Some(Reason::Forbidden),
        };
        assert_eq!(refused.into_read().reason, Some(Reason::ReadRefused));
        let offline = Failure {
            text: String::new(),
            reason: Some(Reason::Offline),
        };
        assert_eq!(offline.into_read().reason, Some(Reason::Offline));
        assert_eq!(Failure::text("odd").into_read().reason, None);
    }

    #[test]
    fn code_reads_as_its_meaning() {
        let text = "the server returned an error: [403 / M_FORBIDDEN] You are not invited";
        let words = reason(text);
        assert_eq!(
            words,
            "You don't have permission to do this. The homeserver said: “You are not invited”"
        );
        assert!(!words.contains("M_"));
        assert!(reason("[429 / M_LIMIT_EXCEEDED] Too many requests").contains("Try again"));
        assert!(reason("error sending request for url").contains("network connection"));
        assert!(reason("could not connect to the service").contains("network connection"));
        assert!(reason("[403 / M_USER_SUSPENDED] Account suspended").contains("suspended"));
        assert!(reason("[401 / M_USER_LOCKED] Account locked").contains("locked"));
    }

    #[test]
    fn unknown_text_gets_general_sentence() {
        assert_eq!(known_reason("something else"), None);
        assert_eq!(reason("something else"), "The homeserver didn't accept it.");
    }

    // A server's text is its own. A code with no sentence isn't a network failure when its
    // text says "connection".
    #[test]
    fn server_text_not_offline() {
        assert_eq!(
            reason_in("[400 / M_UNKNOWN] Connection limit reached, timed out"),
            None
        );
        assert_eq!(
            reason_in("[403 / M_FORBIDDEN] connection refused by policy"),
            Some(Reason::Forbidden)
        );
    }

    #[matrix_sdk_test::async_test]
    async fn test_typed_error_matches_text() {
        use wiremock::matchers::{method, path_regex};
        use wiremock::{Mock, ResponseTemplate};

        #[derive(Debug, thiserror::Error)]
        #[error("wrapped: {0}")]
        struct Wrapped(#[from] matrix_sdk::Error);

        for (code, status, expected) in [
            ("M_FORBIDDEN", 403, Reason::Forbidden),
            ("M_NOT_FOUND", 404, Reason::NotFound),
            ("M_TOO_LARGE", 413, Reason::TooLarge),
            ("M_LIMIT_EXCEEDED", 429, Reason::RateLimited(None)),
        ] {
            let (server, client) = crate::test_support::mock_client().await;
            Mock::given(method("PUT"))
                .and(path_regex("displayname"))
                .respond_with(
                    ResponseTemplate::new(status)
                        .set_body_json(serde_json::json!({"errcode": code, "error": "no"})),
                )
                .mount(server.server())
                .await;
            let error = client
                .account()
                .set_display_name(Some("Ana"))
                .await
                .expect_err("a refusal");
            assert_eq!(of_error(&error), Some(expected), "{error}");
            assert_eq!(reason_in(&error.to_string()), Some(expected), "{error}");
            let wrapped = Wrapped(error);
            assert_eq!(of_error(&wrapped), Some(expected));
        }
    }

    // A typed reason wins, then a code in the text. With neither, the head stands alone.
    // The text never reaches the user's sentence.
    #[test]
    fn failure_gives_reason_after_head() {
        let typed = Failure {
            text: "something odd".to_owned(),
            reason: Some(Reason::TooLarge),
        };
        assert_eq!(
            typed.after("It did not go"),
            format!("It did not go. {}", Reason::TooLarge.words())
        );

        let coded = Failure::text("[403 / M_FORBIDDEN] no");
        assert_eq!(coded.words(), Some(Reason::Forbidden.words()));

        let plain = Failure::text("the pins of the room did not read");
        assert_eq!(plain.words(), None);
        assert_eq!(plain.after("It did not go"), "It did not go");
        assert!(
            !plain.after("It did not go").contains("pins"),
            "text stays in log"
        );
    }

    // An `M_` inside a URL isn't a code. A request that never went out still reads as a network
    // failure. A code after a space or `[` counts.
    #[test]
    fn m_inside_address_not_code() {
        let offline = "error sending request for url \
                       (https://hs.example/_matrix/client/v3/rooms/!abcM_xyz:hs/state/M_FOO)";
        assert_eq!(code_in(offline), None);
        assert_eq!(known_reason(offline), Some(Reason::Offline.words()));
        assert_eq!(
            code_in("[403 / M_FORBIDDEN] no"),
            Some(ErrorCode::Forbidden)
        );
        assert_eq!(code_in("M_NOT_FOUND"), Some(ErrorCode::NotFound));
    }

    #[test]
    fn refusal_adds_server_words() {
        let failure = Failure::text("failed: [403 / M_FORBIDDEN] You are banned from this room");
        assert_eq!(
            failure.after("Couldn't join"),
            "Couldn't join. You don't have permission to do this. \
             The homeserver said: “You are banned from this room”"
        );
        assert_eq!(
            Failure::text("[403 / M_FORBIDDEN] Forbidden").words(),
            Some(Reason::Forbidden.words())
        );
        let locked = known_reason("[401 / M_USER_LOCKED] This account has been locked");
        assert_eq!(locked, Some(Reason::Locked.words()));
    }

    #[test]
    fn server_words_cleaned_and_cut() {
        let said = |text: &str| said_in(text).expect("server words");
        assert_eq!(
            said("[403 / M_FORBIDDEN] see https://h.example/rules for why\nsecond line"),
            "see an address for why"
        );
        assert_eq!(
            said("[403 / M_FORBIDDEN] spam \u{202e}gnissap here"),
            "spam gnissap here"
        );
        let long = format!("[403 / M_FORBIDDEN] {}", "word ".repeat(100));
        assert_eq!(said(&long).chars().count(), 161);
        assert_eq!(said_in("[403 / M_FORBIDDEN]"), None);
        assert_eq!(
            said(&format!(
                "[403 / M_FORBIDDEN] Can't redact ${} or $ev2:hs.org in !room:example.org for $5",
                "a".repeat(43)
            )),
            "Can't redact an event or an event in a room for $5"
        );
        let v12 = format!("!{}", "b".repeat(43));
        assert_eq!(
            said(&format!(
                "[403 / M_FORBIDDEN] no ('!r:x.org') (!r:x.org) room_id=!r:x.org \"$e:x.org\" \u{200b}!r:x.org {v12} \
                 {{\"room_id\":\"!r:x.org\"}} id:!r:x.org `!r:x.org` *$e:x.org* «!r:x.org» \u{301}!r:x.org"
            )),
            "no a room a room a room an event a room a room a room a room a room an event a room a room"
        );
        assert_eq!(
            said("[403 / M_FORBIDDEN] costs $5: try !help: now"),
            "costs $5: try !help: now"
        );
        let cjk = "字".repeat(14);
        assert_eq!(
            said(&format!(
                "[403 / M_FORBIDDEN] at $5:00 or $1:1 !note:see !{cjk}"
            )),
            format!("at $5:00 or $1:1 !note:see !{cjk}")
        );
        let huge = format!("[403 / M_FORBIDDEN] a b {}", "x".repeat(1_000_000));
        assert!(said(&huge).chars().count() <= 161);
        assert_eq!(said_in("M_FORBIDDEN without brackets here"), None);
        assert_eq!(said_in("no code at all in this text"), None);
    }

    #[test]
    fn uncoded_refusal_keeps_server_words() {
        let text = "[400 / M_UNKNOWN] Room creation is disabled here";
        assert_eq!(known_reason(text), None);
        assert_eq!(
            reason(text),
            "The homeserver didn't accept it. \
             The homeserver said: “Room creation is disabled here”"
        );
        assert_eq!(
            Failure::text(text).after("Couldn't create the room"),
            "Couldn't create the room. The homeserver said: “Room creation is disabled here”"
        );
    }

    #[test]
    fn spec_codes_have_own_words() {
        for (code, expected) in [
            ("M_RESOURCE_LIMIT_EXCEEDED", Reason::ServerFull),
            ("M_USER_DEACTIVATED", Reason::Deactivated),
            ("M_UNSUPPORTED_ROOM_VERSION", Reason::RoomVersion),
            ("M_INCOMPATIBLE_ROOM_VERSION", Reason::RoomVersion),
            ("M_GUEST_ACCESS_FORBIDDEN", Reason::NoGuests),
            ("M_UNABLE_TO_AUTHORISE_JOIN", Reason::JoinNotApproved),
            ("M_UNABLE_TO_GRANT_JOIN", Reason::JoinNotApproved),
            ("M_CANNOT_LEAVE_SERVER_NOTICE_ROOM", Reason::NoticeRoom),
        ] {
            assert_eq!(
                reason_in(&format!("[400 / {code}] x")),
                Some(expected),
                "{code}"
            );
        }
        let all = [
            Reason::ServerFull,
            Reason::Deactivated,
            Reason::RoomVersion,
            Reason::NoGuests,
            Reason::JoinNotApproved,
            Reason::NoticeRoom,
            Reason::Forbidden,
        ];
        let words: std::collections::HashSet<String> = all.iter().map(|r| r.words()).collect();
        assert_eq!(words.len(), all.len());
    }

    #[test]
    fn rate_limit_names_wait() {
        use matrix_sdk::ruma::api::error::LimitExceededErrorData;
        use std::time::Duration;
        let words = |wait| Reason::RateLimited(wait).words();
        assert!(words(None).ends_with("Try again in a minute."));
        assert!(words(Some(1)).ends_with("Try again in 1 second."));
        assert!(words(Some(30)).ends_with("Try again in 30 seconds."));
        assert!(words(Some(91)).ends_with("Try again in 2 minutes."));
        assert!(words(Some(3600)).ends_with("Try again in 60 minutes."));
        assert!(words(Some(3601)).ends_with("Try again later."));
        let mut data = LimitExceededErrorData::new();
        data.retry_after = Some(RetryAfter::Delay(Duration::from_millis(1500)));
        assert_eq!(
            of_kind(&ErrorKind::LimitExceeded(data)),
            Some(Reason::RateLimited(Some(2)))
        );
        assert_eq!(wait_of(Some(&RetryAfter::Delay(Duration::ZERO))), Some(1));
        let past = std::time::SystemTime::UNIX_EPOCH;
        assert_eq!(wait_of(Some(&RetryAfter::DateTime(past))), Some(1));
    }
}
