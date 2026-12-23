use matrix_sdk::notification_settings::{
    IsEncrypted, IsOneToOne, NotificationSettings, RoomNotificationMode,
};
use matrix_sdk::ruma::push::{PredefinedOverrideRuleId, RuleKind};
use matrix_sdk::Client;

/// The SDK keeps this instance current from sync and its own writes, while a fresh one learns of a
/// write only at the next sync. So it is cached per session generation.
pub(crate) async fn settings(client: &Client) -> NotificationSettings {
    let generation = crate::matrix::current_session_generation();
    if let Some((held, settings)) = crate::support::locks::lock(&SHARED).as_ref() {
        if *held == generation {
            return settings.clone();
        }
    }
    let fresh = client.notification_settings().await;
    // Don't cache for an ended session.
    if crate::matrix::session_is(generation) {
        *crate::support::locks::lock(&SHARED) = Some((generation, fresh.clone()));
    }
    fresh
}

static SHARED: std::sync::Mutex<Option<(u64, NotificationSettings)>> = std::sync::Mutex::new(None);

pub(crate) fn forget() {
    crate::support::locks::lock(&SHARED).take();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools)]
pub(crate) struct Defaults {
    pub direct_all: bool,
    pub rooms_all: bool,
    pub user_mentions: bool,
    pub room_mentions: bool,
}

/// Clients older than Matrix 1.7 still trigger the deprecated rule.
#[expect(deprecated)]
fn mention_rules(room: bool) -> [PredefinedOverrideRuleId; 2] {
    if room {
        [
            PredefinedOverrideRuleId::IsRoomMention,
            PredefinedOverrideRuleId::RoomNotif,
        ]
    } else {
        [
            PredefinedOverrideRuleId::IsUserMention,
            PredefinedOverrideRuleId::ContainsDisplayName,
        ]
    }
}

/// The unencrypted rule speaks for both, as this app writes the two together.
pub(crate) async fn defaults(client: &Client) -> Defaults {
    let settings = settings(client).await;
    let all = |mode: RoomNotificationMode| mode == RoomNotificationMode::AllMessages;
    let direct = settings
        .get_default_room_notification_mode(IsEncrypted::No, IsOneToOne::Yes)
        .await;
    let rooms = settings
        .get_default_room_notification_mode(IsEncrypted::No, IsOneToOne::No)
        .await;
    let enabled = |rule: PredefinedOverrideRuleId| {
        let settings = settings.clone();
        async move {
            settings
                .is_push_rule_enabled(RuleKind::Override, rule.as_str())
                .await
                .unwrap_or(true)
        }
    };
    Defaults {
        direct_all: all(direct),
        rooms_all: all(rooms),
        user_mentions: enabled(PredefinedOverrideRuleId::IsUserMention).await,
        room_mentions: enabled(PredefinedOverrideRuleId::IsRoomMention).await,
    }
}

pub(crate) async fn set_default(client: &Client, direct: bool, all: bool) -> Result<(), String> {
    let settings = settings(client).await;
    let mode = if all {
        RoomNotificationMode::AllMessages
    } else {
        RoomNotificationMode::MentionsAndKeywordsOnly
    };
    for encrypted in [IsEncrypted::Yes, IsEncrypted::No] {
        settings
            .set_default_room_notification_mode(encrypted, IsOneToOne::from(direct), mode)
            .await
            .map_err(|error| crate::domain::error_text::Failure::from(error).to_string())?;
    }
    Ok(())
}

/// An error for a missing older rule is not a failure.
pub(crate) async fn set_mentions(client: &Client, room: bool, enabled: bool) -> Result<(), String> {
    let settings = settings(client).await;
    let [current, older] = mention_rules(room);
    settings
        .set_push_rule_enabled(RuleKind::Override, current.as_str(), enabled)
        .await
        .map_err(|error| crate::domain::error_text::Failure::from(error).to_string())?;
    if let Err(error) = settings
        .set_push_rule_enabled(RuleKind::Override, older.as_str(), enabled)
        .await
    {
        tracing::debug!(%error, "failed to change older mention rule");
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Category {
    Invites,
    Calls,
    Edits,
    Notices,
}

impl Category {
    pub(crate) const ALL: [Self; 4] = [Self::Invites, Self::Calls, Self::Edits, Self::Notices];

    // The rule, and whether it notifies while on. A suppressing rule notifies while it is off.
    fn rule(self) -> (RuleKind, &'static str, bool) {
        use matrix_sdk::ruma::push::PredefinedUnderrideRuleId;
        match self {
            Self::Invites => (
                RuleKind::Override,
                PredefinedOverrideRuleId::InviteForMe.as_str(),
                true,
            ),
            Self::Calls => (
                RuleKind::Underride,
                PredefinedUnderrideRuleId::Call.as_str(),
                true,
            ),
            Self::Edits => (
                RuleKind::Override,
                PredefinedOverrideRuleId::SuppressEdits.as_str(),
                false,
            ),
            Self::Notices => (
                RuleKind::Override,
                PredefinedOverrideRuleId::SuppressNotices.as_str(),
                false,
            ),
        }
    }
}

pub(crate) async fn category_on(client: &Client, category: Category) -> Option<bool> {
    let (kind, id, on_notifies) = category.rule();
    let enabled = settings(client)
        .await
        .is_push_rule_enabled(kind, id)
        .await
        .ok()?;
    Some(enabled == on_notifies)
}

pub(crate) async fn category_allows(client: &Client, category: Category) -> bool {
    permits(category_on(client, category).await)
}

fn permits(on: Option<bool>) -> bool {
    on != Some(false)
}

pub(crate) async fn set_category(
    client: &Client,
    category: Category,
    notify: bool,
) -> Result<(), String> {
    let (kind, id, on_notifies) = category.rule();
    settings(client)
        .await
        .set_push_rule_enabled(kind, id, notify == on_notifies)
        .await
        .map_err(|error| crate::domain::error_text::Failure::from(error).to_string())
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::push::PredefinedOverrideRuleId;

    #[test]
    fn each_category_has_distinct_rule() {
        use super::Category;
        let rules: std::collections::HashSet<&str> = Category::ALL
            .iter()
            .map(|category| category.rule().1)
            .collect();
        assert_eq!(rules.len(), Category::ALL.len());
        assert!(!rules.contains(".m.rule.reaction"), "reaction rule unused");
        assert!(!Category::Edits.rule().2 && !Category::Notices.rule().2);
        assert!(Category::Invites.rule().2 && Category::Calls.rule().2);
    }

    #[test]
    fn only_off_rule_refuses_notice() {
        assert!(super::permits(Some(true)));
        assert!(super::permits(None));
        assert!(!super::permits(Some(false)));
    }

    use super::mention_rules;

    fn held_generation() -> Option<u64> {
        crate::support::locks::lock(&super::SHARED)
            .as_ref()
            .map(|(generation, _)| *generation)
    }

    #[test]
    fn settings_follow_session() {
        let runtime = crate::test_support::current_runtime();
        runtime.block_on(async {
            let (_server, client) = crate::test_support::mock_client().await;
            crate::matrix::set_session_active(true);
            super::settings(&client).await;
            assert_eq!(
                held_generation(),
                Some(crate::matrix::current_session_generation())
            );
            super::forget();
            assert_eq!(held_generation(), None);
            super::settings(&client).await;
            crate::matrix::retire_session_generation();
            super::settings(&client).await;
            assert_eq!(
                held_generation(),
                Some(crate::matrix::current_session_generation())
            );
            super::forget();
            crate::matrix::set_session_active(false);
            super::settings(&client).await;
            assert_eq!(held_generation(), None);
        });
    }

    #[expect(deprecated)]
    #[test]
    fn mention_switch_covers_older_rule() {
        assert_eq!(
            mention_rules(false),
            [
                PredefinedOverrideRuleId::IsUserMention,
                PredefinedOverrideRuleId::ContainsDisplayName
            ]
        );
        assert_eq!(
            mention_rules(true),
            [
                PredefinedOverrideRuleId::IsRoomMention,
                PredefinedOverrideRuleId::RoomNotif
            ]
        );
    }
}
