//! Extended profile (MSC4133, stable in Matrix 1.16). The status is written under the SDK's
//! unstable key.

use crate::domain::error_text::Failure;
use gettextrs::gettext;
use matrix_sdk::ruma::api::error::ErrorCode;
use matrix_sdk::ruma::api::{FeatureFlag, MatrixVersion, SupportedVersions};
use matrix_sdk::ruma::profile::ProfileFieldValue;
use matrix_sdk::ruma::OwnedUserId;
use matrix_sdk::Client;

const TIME_ZONE: &str = "m.tz";

pub(crate) const STATUS: &str = "m.status";

const STATUS_UNSTABLE: &str = "org.matrix.msc4426.status";

pub(crate) fn is_status(key: &str) -> bool {
    key == STATUS || key == STATUS_UNSTABLE
}

const SHOWN_ELSEWHERE: [&str; 2] = ["displayname", "avatar_url"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProfileField {
    pub key: String,
    pub label: String,
    pub value: String,
}

// `M_NOT_FOUND` means no profile, which is a valid empty answer. Any other 404, such as an unknown
// endpoint or a proxy page, is a failure.
async fn read_fields(client: &Client, user_id: &OwnedUserId) -> Result<Vec<ProfileField>, Failure> {
    // Some homeservers refuse unauthenticated reads.
    match client.account().fetch_user_profile_of(user_id).await {
        Ok(response) => Ok(fields_of(&response)),
        Err(error) => {
            let status = error
                .as_client_api_error()
                .map(|api| api.status_code.as_u16());
            // The error text can name the user.
            tracing::info!(?status, "{}", read_failure(status));
            let missing = error
                .client_api_error_kind()
                .is_some_and(|kind| kind.errcode() == ErrorCode::NotFound);
            if missing {
                Ok(Vec::new())
            } else {
                Err(Failure::from(error).into_read())
            }
        }
    }
}

fn read_failure(status: Option<u16>) -> &'static str {
    match status {
        Some(401 | 403) => "the homeserver refused the profile read",
        Some(404) => "the profile has no extra fields",
        _ => "could not read the profile fields",
    }
}

// `None` when `/versions` failed, which means unknown.
pub(crate) async fn supports_extended_profiles(client: &Client) -> Option<bool> {
    match client.supported_versions().await {
        Ok(supported) => Some(takes_profile_fields(&supported)),
        Err(error) => {
            tracing::info!(%error, "failed to read what homeserver supports");
            None
        }
    }
}

pub(super) const PROFILE_FIELDS: [&str; 2] = ["uk.tcpip.msc4133", "uk.tcpip.msc4133.stable"];

/// The `.stable` flag covers a homeserver that has the stable endpoints but announces an older
/// version.
fn takes_profile_fields(supported: &SupportedVersions) -> bool {
    supported.versions.contains(&MatrixVersion::V1_16)
        || PROFILE_FIELDS
            .into_iter()
            .any(|flag| supported.features.contains(&FeatureFlag::from(flag)))
}

pub(crate) async fn set_time_zone(client: &Client, zone: &str) -> Result<(), String> {
    client
        .account()
        .set_profile_field(ProfileFieldValue::TimeZone(zone.to_owned()))
        .await
        .map_err(|error| crate::domain::error_text::Failure::from(error).to_string())
}

pub(crate) async fn clear_time_zone(client: &Client) -> Result<(), String> {
    client
        .account()
        .delete_profile_field(matrix_sdk::ruma::profile::ProfileFieldName::from(TIME_ZONE))
        .await
        .map_err(|error| crate::domain::error_text::Failure::from(error).to_string())
}

pub(crate) async fn set_status(client: &Client, emoji: &str, text: &str) -> Result<(), String> {
    if emoji.trim().is_empty() && text.trim().is_empty() {
        return clear_status(client).await;
    }
    client
        .account()
        .set_status(emoji.trim().to_owned(), text.trim().to_owned())
        .await
        .map_err(|error| crate::domain::error_text::Failure::from(error).to_string())
}

async fn clear_status(client: &Client) -> Result<(), String> {
    client
        .account()
        .clear_status()
        .await
        .map_err(|error| crate::domain::error_text::Failure::from(error).to_string())
}

pub(crate) async fn my_status(client: &Client) -> Option<(String, String)> {
    let response = client.account().fetch_user_profile().await.ok()?;
    let value = response.iter().find(|(key, _)| is_status(key.as_str()))?.1;
    let parts = status_parts(value);
    (!parts.0.is_empty() || !parts.1.is_empty()).then_some(parts)
}

fn status_parts(value: &serde_json::Value) -> (String, String) {
    if let serde_json::Value::String(text) = value {
        return (String::new(), text.trim().to_owned());
    }
    let field = |key: &str| {
        value
            .get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    (field("emoji"), field("text"))
}

fn status_line(value: &serde_json::Value) -> String {
    let (emoji, text) = status_parts(value);
    join_status(&emoji, &text)
}

/// The Profiles extension fills the hero, so no request is sent. `None` with several heroes or no
/// status.
pub(crate) async fn hero_status(room: &matrix_sdk::Room) -> Option<String> {
    let heroes = room.heroes().await;
    let [hero] = heroes.as_slice() else {
        return None;
    };
    let status = hero.status.as_ref()?;
    status_shown(&status.emoji, &status.text)
}

fn status_shown(emoji: &str, text: &str) -> Option<String> {
    let line = crate::support::chars::visible(&join_status(emoji, text));
    let line = line.trim();
    (!line.is_empty()).then(|| line.to_owned())
}

/// Sends no request. `Some(None)` is a call with no published start time.
pub(crate) async fn hero_call(room: &matrix_sdk::Room) -> Option<Option<u64>> {
    let heroes = room.heroes().await;
    let [hero] = heroes.as_slice() else {
        return None;
    };
    let call = hero.call.as_ref()?;
    Some(
        call.call_joined_ts
            .map(|at| u64::from(at.get()) * 1000)
            .filter(|ms| *ms > 0),
    )
}

pub(crate) fn call_line(joined_ms: Option<u64>, now_ms: u64) -> String {
    let in_a_call = gettext("In a call");
    let Some(joined_ms) = joined_ms else {
        return in_a_call;
    };
    let Some(age) = crate::support::time::age_ms(now_ms, joined_ms) else {
        return in_a_call;
    };
    match call_length(age) {
        None => in_a_call,
        Some(length) => format!("{in_a_call} · {length}"),
    }
}

fn call_length(age_ms: u64) -> Option<String> {
    const MINUTE: u64 = 60_000;
    const HOUR: u64 = 60 * MINUTE;
    if age_ms < MINUTE {
        return None;
    }
    if age_ms < HOUR {
        let minutes = age_ms / MINUTE;
        // Translators: the time a person is in a call, such as "5m".
        return Some(gettext("{n}m").replace("{n}", &minutes.to_string()));
    }
    let hours = age_ms / HOUR;
    // Translators: the time a person is in a call, such as "2h".
    Some(gettext("{n}h").replace("{n}", &hours.to_string()))
}

const STATUS_CHARS: usize = 256;

pub(super) fn join_status(emoji: &str, text: &str) -> String {
    let (emoji, text) = (emoji.trim(), text.trim());
    let line = match (emoji.is_empty(), text.is_empty()) {
        (true, _) => text.to_owned(),
        (false, true) => emoji.to_owned(),
        (false, false) => format!("{emoji} {text}"),
    };
    crate::support::chars::prefix(&line, STATUS_CHARS).to_owned()
}

pub(crate) async fn my_time_zone(client: &Client) -> Result<Option<String>, Failure> {
    let user_id = client
        .user_id()
        .ok_or_else(|| Failure::text("not signed in"))?
        .to_owned();
    Ok(read_fields(client, &user_id)
        .await?
        .into_iter()
        .find(|field| field.key == TIME_ZONE)
        .map(|field| field.value))
}

pub(crate) async fn contact_fields(
    client: &Client,
    user_id: &OwnedUserId,
) -> (Option<String>, Option<String>) {
    let Ok(fields) = read_fields(client, user_id).await else {
        return (None, None);
    };
    let status = fields
        .iter()
        .find(|field| is_status(&field.key))
        .map(|field| field.value.clone());
    let zone = fields
        .iter()
        .find(|field| field.key == TIME_ZONE)
        .map(|field| field.value.clone());
    (status, zone)
}

pub(crate) fn fields_of(
    response: &matrix_sdk::ruma::api::client::profile::get_profile::v3::Response,
) -> Vec<ProfileField> {
    readable_fields(response.iter().map(|(key, value)| (key.clone(), value)))
}

fn readable_fields<'a>(
    fields: impl Iterator<Item = (String, &'a serde_json::Value)>,
) -> Vec<ProfileField> {
    let mut out: Vec<ProfileField> = fields
        .filter(|(key, _)| !SHOWN_ELSEWHERE.contains(&key.as_str()))
        .filter_map(|(key, value)| {
            let value = if is_status(&key) {
                status_line(value)
            } else if key == PRONOUNS {
                pronoun_line(value)
            } else {
                one_line(value)
            };
            // Another user wrote both. Strip characters that change the text direction.
            let value = crate::support::chars::visible(&value);
            (!value.is_empty()).then(|| ProfileField {
                label: crate::support::chars::visible(&field_label(&key)),
                key,
                value,
            })
        })
        .collect();
    out.sort_by_cached_key(|field| {
        let rank = match field.key.as_str() {
            key if is_status(key) => 0,
            TIME_ZONE => 1,
            PRONOUNS => 2,
            _ => 3,
        };
        (rank, field.key.clone())
    });
    out
}

fn field_label(key: &str) -> String {
    match key {
        key if is_status(key) => gettext("Status"),
        TIME_ZONE => gettext("Time zone"),
        PRONOUNS => gettext("Pronouns"),
        // Keys other clients write for a bio. The spec standardizes none, and Breve only reads
        // them.
        "m.bio" | "bio" | "us.cloke.msc4175.bio" => gettext("About"),
        other => other.to_owned(),
    }
}

const PRONOUNS: &str = "io.fsky.nyx.pronouns";

fn pronoun_line(value: &serde_json::Value) -> String {
    let Some(list) = value.as_array() else {
        return one_line(value);
    };
    list.iter()
        .filter_map(|entry| entry.get("summary").and_then(serde_json::Value::as_str))
        .map(str::trim)
        .filter(|summary| !summary.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn one_line(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.trim().to_owned(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod sdk_tests;
