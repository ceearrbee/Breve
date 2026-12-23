use std::time::Duration;

use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::{Client, Room, RoomState};
use serde_json::{json, Value};

use crate::domain::parental::{allowlist_content, Limit, Settings};

const STABLE_TYPE: &str = "m.invite_permission_config";
const MSC4155_TYPE: &str = "org.matrix.msc4155.invite_permission_config";
const EARLIER: &str = "io.github.ceearrbee.Breve.earlier";

// Returns the stable event and the MSC4155 one. `None` when nothing blocks.
fn contents(settings: Option<&Settings>) -> Option<(Value, Value)> {
    let settings = settings.filter(|settings| settings.blocks(Limit::Invites))?;
    Some(match settings.allow.as_deref() {
        None => (json!({ "default_action": "block" }), json!({})),
        Some(allow) => (json!({}), allowlist_content(allow)),
    })
}

// What to write over `held`: `rules` with the earlier rules kept inside, or those rules again when
// `rules` is `None`. `None` leaves an event Breve didn't write.
fn replacement(mut held: Value, rules: Option<Value>) -> Option<Value> {
    let earlier = held.get_mut(EARLIER).map(Value::take);
    let Some(mut rules) = rules else {
        return earlier;
    };
    rules[EARLIER] = earlier.unwrap_or(held);
    Some(rules)
}

/// Run on the tokio runtime.
pub(crate) async fn apply(client: &Client, settings: Option<&Settings>) -> matrix_sdk::Result<()> {
    let (stable, listed) = contents(settings).unzip();
    for (kind, rules) in [(STABLE_TYPE, stable), (MSC4155_TYPE, listed)] {
        let held = match client.account().fetch_account_data(kind.into()).await? {
            Some(raw) => raw.deserialize_as_unchecked::<Value>()?,
            None => json!({}),
        };
        if let Some(content) = replacement(held, rules) {
            let raw = Raw::new(&content)?.cast_unchecked();
            client
                .account()
                .set_account_data_raw(kind.into(), raw)
                .await?;
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Screened {
    Allowed,
    Declined,
    Failed,
}

const RETRIES: [Duration; 2] = [Duration::from_secs(30), Duration::from_mins(5)];

/// Run on the tokio runtime.
pub(crate) async fn may_accept(room: &Room) -> bool {
    let Some(settings) =
        crate::support::parent_lock::current().filter(|settings| settings.blocks(Limit::Invites))
    else {
        return true;
    };
    room.invite_details().await.is_ok_and(|details| {
        details
            .inviter
            .is_some_and(|member| settings.invite_allowed(member.user_id().as_str()))
    })
}

/// Run on the tokio runtime.
pub(crate) async fn decline_if_refused(room: &Room, settings: &Settings) -> Screened {
    let Ok(details) = room.invite_details().await else {
        return Screened::Failed;
    };
    let inviter = details
        .inviter
        .as_ref()
        .map(|member| member.user_id().as_str());
    if inviter.is_some_and(|inviter| settings.invite_allowed(inviter)) {
        return Screened::Allowed;
    }
    for wait in std::iter::once(Duration::ZERO).chain(RETRIES) {
        tokio::time::sleep(wait).await;
        if room.state() != RoomState::Invited {
            return Screened::Declined;
        }
        // The parent can have allowed the inviter, or lifted the limit, during the wait.
        let refused = wait.is_zero()
            || crate::support::parent_lock::current().is_some_and(|now| {
                now.blocks(Limit::Invites)
                    && !inviter.is_some_and(|inviter| now.invite_allowed(inviter))
            });
        if !refused {
            return Screened::Allowed;
        }
        match crate::matrix::forget::decline_invite(room).await {
            Ok(()) => return Screened::Declined,
            Err(error) => tracing::warn!(%error, "declining a refused invite failed"),
        }
    }
    Screened::Failed
}

pub(crate) fn screen_held(client: &Client, settings: &Settings) {
    if !settings.blocks(Limit::Invites) {
        return;
    }
    for room in client.invited_rooms() {
        let settings = settings.clone();
        tokio::spawn(async move { decline_if_refused(&room, &settings).await });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_blocks_with_stable_event() {
        let (stable, listed) = contents(Some(&Settings::default())).expect("blocks");
        assert_eq!(stable, json!({ "default_action": "block" }));
        assert_eq!(listed, json!({}));
    }

    #[test]
    fn list_replaces_stable_block() {
        let settings = Settings {
            allow: Some(vec!["@alice:example.org".to_owned()]),
            ..Settings::default()
        };
        let (stable, listed) = contents(Some(&settings)).expect("blocks");
        assert_eq!(stable, json!({}));
        assert_eq!(listed["blocked_servers"], json!(["*"]));
    }

    #[test]
    fn lifted_limit_has_no_rules() {
        let mut settings = Settings::default();
        settings.off.insert(Limit::Invites);
        assert_eq!(contents(Some(&settings)), None);
        assert_eq!(contents(None), None);
    }

    #[test]
    fn earlier_rules_survive_rewrites() {
        let theirs = json!({ "blocked_users": ["@bob:example.org"] });
        let once = replacement(theirs.clone(), Some(json!({}))).expect("written");
        let twice = replacement(once, Some(json!({ "blocked_servers": ["*"] }))).expect("written");
        assert_eq!(twice["blocked_servers"], json!(["*"]));
        assert_eq!(replacement(twice, None), Some(theirs));
    }

    #[test]
    fn foreign_rules_are_not_cleared() {
        let theirs = json!({ "blocked_users": ["@bob:example.org"] });
        assert_eq!(replacement(theirs, None), None);
    }
}
