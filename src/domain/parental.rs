use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// A limit missing from [`Settings::off`] is on, so a limit added later starts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Limit {
    Invites,
    Joining,
    NewConversations,
    Bridges,
    PrivateMedia,
    InvitePictures,
    LinkPreviews,
    GifSearch,
    WebSearch,
    AddingStickers,
    Links,
    Widgets,
    Location,
    StayHidden,
    Profile,
    ContactDetails,
    Account,
}

impl Limit {
    pub(crate) const ALL: [Self; 17] = [
        Self::Invites,
        Self::Joining,
        Self::NewConversations,
        Self::Bridges,
        Self::PrivateMedia,
        Self::InvitePictures,
        Self::LinkPreviews,
        Self::GifSearch,
        Self::WebSearch,
        Self::AddingStickers,
        Self::Links,
        Self::Widgets,
        Self::Location,
        Self::StayHidden,
        Self::Profile,
        Self::ContactDetails,
        Self::Account,
    ];
}

/// Whole local hours, `from` in and `until` out. `until < from` crosses midnight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Hours {
    pub(crate) from: u8,
    pub(crate) until: u8,
}

impl Hours {
    pub(crate) const DEFAULT: Self = Self { from: 7, until: 20 };

    fn on_its_day(self, hour: u8) -> bool {
        match self.from.cmp(&self.until) {
            std::cmp::Ordering::Equal => true,
            std::cmp::Ordering::Less => (self.from..self.until).contains(&hour),
            std::cmp::Ordering::Greater => hour >= self.from,
        }
    }

    fn on_next_day(self, hour: u8) -> bool {
        self.until < self.from && hour < self.until
    }
}

/// `weekday` runs from 1 (Monday) to 7, and `unix` is in seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Moment {
    pub(crate) weekday: u8,
    pub(crate) hour: u8,
    pub(crate) unix: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    /// Off lifts every limit and keeps the password.
    pub(crate) enabled: bool,
    #[serde(deserialize_with = "known_limits")]
    pub(crate) off: BTreeSet<Limit>,
    pub(crate) hours: Option<Hours>,
    /// `None` uses `hours` every day.
    pub(crate) weekend: Option<Hours>,
    /// Unix time until which a parent lifted the hours.
    pub(crate) extra_until: Option<i64>,
    /// User IDs and server globs whose invites get through (MSC4155). `None` blocks every invite.
    pub(crate) allow: Option<Vec<String>>,
}

// A name from a newer build is skipped, which leaves that limit on.
fn known_limits<'de, D: serde::Deserializer<'de>>(from: D) -> Result<BTreeSet<Limit>, D::Error> {
    let names = Vec::<serde_json::Value>::deserialize(from)?;
    Ok(names
        .into_iter()
        .filter_map(|name| serde_json::from_value(name).ok())
        .collect())
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            off: BTreeSet::new(),
            hours: Some(Hours::DEFAULT),
            weekend: None,
            extra_until: None,
            allow: None,
        }
    }
}

impl Settings {
    pub(crate) fn blocks(&self, limit: Limit) -> bool {
        self.enabled && !self.off.contains(&limit)
    }

    pub(crate) fn invite_allowed(&self, inviter: &str) -> bool {
        if !self.blocks(Limit::Invites) {
            return true;
        }
        let Some(allow) = &self.allow else {
            return false;
        };
        let server = inviter.split_once(':').map(|(_, server)| server);
        allow.iter().any(|entry| {
            let against = if entry.starts_with('@') {
                Some(inviter)
            } else {
                server
            };
            against.is_some_and(|against| wildmatch::WildMatch::new(entry).matches(against))
        })
    }

    pub(crate) fn resting_until(&self, now: Moment) -> Option<u8> {
        let every_day = self.hours.filter(|_| self.enabled)?;
        if self.extra_until.is_some_and(|until| now.unix < until) {
            return None;
        }
        let hours_on = |weekday: u8| match self.weekend {
            Some(weekend) if weekday >= 6 => weekend,
            _ => every_day,
        };
        let open = |weekday: u8, hour: u8| {
            let yesterday = if weekday == 1 { 7 } else { weekday - 1 };
            hours_on(weekday).on_its_day(hour) || hours_on(yesterday).on_next_day(hour)
        };
        if open(now.weekday, now.hour) {
            return None;
        }
        let tomorrow = now.weekday % 7 + 1;
        (now.hour + 1..24)
            .find(|hour| open(now.weekday, *hour))
            .or_else(|| (0..24).find(|hour| open(tomorrow, *hour)))
    }
}

/// Lets the listed people and servers in and keeps every other server out (MSC4155).
pub(crate) fn allowlist_content(allow: &[String]) -> serde_json::Value {
    let (users, servers): (Vec<&String>, Vec<&String>) =
        allow.iter().partition(|entry| entry.starts_with('@'));
    serde_json::json!({
        "allowed_users": users,
        "allowed_servers": servers,
        "blocked_servers": ["*"],
    })
}

pub(crate) fn allow_entry(text: &str) -> Option<String> {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix('@') {
        let (local, server) = rest.split_once(':')?;
        let ok = !local.is_empty() && !server.is_empty();
        ok.then(|| format!("@{local}:{}", server.to_ascii_lowercase()))
    } else {
        let ok = !text.is_empty() && !text.contains(['@', ' ', '/']);
        ok.then(|| text.to_ascii_lowercase())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALICE: &str = "@alice:example.org";
    const MONDAY: u8 = 1;
    const FRIDAY: u8 = 5;
    const SATURDAY: u8 = 6;
    const SUNDAY: u8 = 7;

    fn at(weekday: u8, hour: u8) -> Moment {
        Moment {
            weekday,
            hour,
            unix: 1_000,
        }
    }

    fn open_on(settings: &Settings, weekday: u8, hour: u8) -> bool {
        settings.resting_until(at(weekday, hour)).is_none()
    }

    fn with_hours(from: u8, until: u8) -> Settings {
        Settings {
            hours: Some(Hours { from, until }),
            ..Settings::default()
        }
    }

    fn with_allow(allow: &[&str]) -> Settings {
        Settings {
            allow: Some(allow.iter().map(|entry| (*entry).to_owned()).collect()),
            ..Settings::default()
        }
    }

    #[test]
    fn default_blocks_every_limit() {
        let settings = Settings::default();
        assert!(Limit::ALL.iter().all(|limit| settings.blocks(*limit)));
        assert_eq!(settings.hours, Some(Hours { from: 7, until: 20 }));
    }

    #[test]
    fn main_switch_lifts_every_limit() {
        let settings = Settings {
            enabled: false,
            ..Settings::default()
        };
        assert!(!Limit::ALL.iter().any(|limit| settings.blocks(*limit)));
        assert!(settings.invite_allowed(ALICE));
        assert_eq!(settings.resting_until(at(MONDAY, 23)), None);
    }

    #[test]
    fn limit_turned_off_alone() {
        let mut settings = Settings::default();
        settings.off.insert(Limit::Links);
        assert!(!settings.blocks(Limit::Links));
        assert!(settings.blocks(Limit::Joining));
    }

    #[test]
    fn unknown_limit_names_fail_safe() {
        let stored = r#"{"enabled":true,"off":["links"],"hours":null}"#;
        let settings: Settings = serde_json::from_str(stored).expect("parses");
        assert!(!settings.blocks(Limit::Links));
        assert!(settings.blocks(Limit::Location), "absent means on");
        assert_eq!(settings.allow, None);
        assert_eq!((settings.weekend, settings.extra_until), (None, None));
    }

    #[test]
    fn newer_limit_name_is_skipped() {
        let stored = r#"{"enabled":true,"off":["links","from-a-newer-build"]}"#;
        let settings: Settings = serde_json::from_str(stored).expect("parses");
        assert!(!settings.blocks(Limit::Links));
        assert!(settings.blocks(Limit::Joining));
    }

    #[test]
    fn no_list_blocks_every_invite() {
        assert!(!Settings::default().invite_allowed(ALICE));
        assert!(!with_allow(&[]).invite_allowed(ALICE));
    }

    #[test]
    fn list_allows_person_and_server() {
        let settings = with_allow(&[ALICE, "*.example.net"]);
        assert!(settings.invite_allowed(ALICE));
        assert!(!settings.invite_allowed("@bob:example.org"));
        assert!(settings.invite_allowed("@bob:chat.example.net"));
        assert!(!settings.invite_allowed("@bob:example.net.evil"));
        assert!(!settings.invite_allowed("no-server"));
    }

    #[test]
    fn typed_entries_match_inviters() {
        for typed in ["Example.org", "@*:example.org", "@alice:EXAMPLE.org"] {
            let entry = allow_entry(typed).expect("an entry");
            let settings = with_allow(&[&entry]);
            assert!(settings.invite_allowed(ALICE), "{typed}");
            assert!(!settings.invite_allowed("@alice:example.com"), "{typed}");
        }
    }

    #[test]
    fn invites_off_allows_all() {
        let mut settings = Settings::default();
        settings.off.insert(Limit::Invites);
        assert!(settings.invite_allowed("@bob:example.org"));
    }

    #[test]
    fn hours_cross_midnight() {
        let night = with_hours(20, 7);
        for weekday in MONDAY..=SUNDAY {
            assert!([23, 0, 6]
                .iter()
                .all(|hour| open_on(&night, weekday, *hour)));
            assert!(![7, 12].iter().any(|hour| open_on(&night, weekday, *hour)));
            let day = Settings::default();
            assert!([7, 19].iter().all(|hour| open_on(&day, weekday, *hour)));
            assert!(![20, 6].iter().any(|hour| open_on(&day, weekday, *hour)));
            assert!(
                open_on(&with_hours(9, 9), weekday, 3),
                "equal hours allow all"
            );
        }
    }

    #[test]
    fn weekend_has_own_hours() {
        let settings = Settings {
            weekend: Some(Hours {
                from: 10,
                until: 22,
            }),
            ..Settings::default()
        };
        assert!(open_on(&settings, SATURDAY, 21));
        assert!(open_on(&settings, SUNDAY, 21));
        assert!(!open_on(&settings, FRIDAY, 21));
        assert_eq!(settings.resting_until(at(FRIDAY, 21)), Some(10));
        assert_eq!(settings.resting_until(at(SATURDAY, 8)), Some(10));
        assert_eq!(settings.resting_until(at(SUNDAY, 23)), Some(7));
        let off = Settings {
            hours: None,
            ..settings
        };
        assert!(open_on(&off, SATURDAY, 3), "no hours, no weekend hours");
    }

    #[test]
    fn window_past_midnight_keeps_its_day() {
        let late_weekend = Settings {
            weekend: Some(Hours { from: 10, until: 1 }),
            ..Settings::default()
        };
        assert!(!open_on(&late_weekend, SATURDAY, 0), "Friday ends at 20");
        assert!(open_on(&late_weekend, SUNDAY, 0));
        assert!(
            open_on(&late_weekend, MONDAY, 0),
            "Sunday runs past midnight"
        );
        assert_eq!(late_weekend.resting_until(at(MONDAY, 1)), Some(7));
    }

    #[test]
    fn extra_time_expires() {
        let settings = Settings {
            extra_until: Some(2_000),
            ..Settings::default()
        };
        let night = |unix| Moment {
            unix,
            ..at(MONDAY, 22)
        };
        assert_eq!(settings.resting_until(night(1_999)), None);
        assert_eq!(settings.resting_until(night(2_000)), Some(7));
    }

    #[test]
    fn resting_names_opening_hour() {
        let settings = Settings::default();
        assert_eq!(settings.resting_until(at(MONDAY, 21)), Some(7));
        assert_eq!(settings.resting_until(at(MONDAY, 12)), None);
        let free = Settings {
            hours: None,
            ..Settings::default()
        };
        assert_eq!(free.resting_until(at(MONDAY, 3)), None);
    }

    #[test]
    fn allowlist_json_blocks_other_servers() {
        let content = allowlist_content(&[ALICE.to_owned(), "example.net".to_owned()]);
        assert_eq!(content["allowed_users"], serde_json::json!([ALICE]));
        assert_eq!(
            content["allowed_servers"],
            serde_json::json!(["example.net"])
        );
        assert_eq!(content["blocked_servers"], serde_json::json!(["*"]));
    }

    #[test]
    fn allow_entry_checks_shape() {
        assert_eq!(allow_entry(" @alice:example.org ").as_deref(), Some(ALICE));
        assert_eq!(
            allow_entry("*.example.org").as_deref(),
            Some("*.example.org")
        );
        assert_eq!(allow_entry("Example.org").as_deref(), Some("example.org"));
        assert_eq!(
            allow_entry("@Alice:Example.org").as_deref(),
            Some("@Alice:example.org"),
            "an old user ID can have capitals"
        );
        assert_eq!(allow_entry("@alice"), None);
        assert_eq!(allow_entry("@:example.org"), None);
        assert_eq!(allow_entry("two words"), None);
        assert_eq!(allow_entry(""), None);
    }
}
