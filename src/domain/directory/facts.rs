use gettextrs::gettext;

use super::JoinRule;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fact {
    pub title: String,
    pub value: String,
}

fn fact(title: String, value: String) -> Fact {
    Fact { title, value }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct JoiningFacts {
    pub join_rule: JoinRule,
    /// A space the user isn't in appears as its ID.
    pub allowed_spaces: Vec<String>,
    pub in_allowed: bool,
    pub encrypted: Option<bool>,
    pub world_readable: bool,
    pub guest_can_join: bool,
    pub retention: Option<String>,
}

const SPACES_NAMED: usize = 3;

pub(crate) fn joining(facts: &JoiningFacts) -> Vec<Fact> {
    let mut out = vec![fact(gettext("Who can join"), who_can_join(facts))];
    if let Some(encrypted) = facts.encrypted {
        let value = if encrypted {
            gettext("Messages are encrypted")
        } else {
            gettext("Messages are not encrypted")
        };
        out.push(fact(gettext("Encryption"), value));
    }
    let history = if facts.world_readable {
        gettext("Anyone can read the history before they join")
    } else {
        gettext("Only members can read the history")
    };
    out.push(fact(gettext("History"), history));
    let guests = if facts.guest_can_join {
        gettext("A guest account can join")
    } else {
        gettext("A guest account can't join")
    };
    out.push(fact(gettext("Guests"), guests));
    if let Some(retention) = facts.retention.as_ref().filter(|line| !line.is_empty()) {
        out.push(fact(gettext("Messages kept"), retention.clone()));
    }
    out
}

fn who_can_join(facts: &JoiningFacts) -> String {
    if !facts.join_rule.uses_spaces() || facts.allowed_spaces.is_empty() {
        return facts.join_rule.label();
    }
    let mut names: Vec<&str> = facts
        .allowed_spaces
        .iter()
        .take(SPACES_NAMED)
        .map(String::as_str)
        .collect();
    let rest = facts.allowed_spaces.len().saturating_sub(SPACES_NAMED);
    let more = (rest > 0).then(|| crate::support::i18n::ngettext("{n} other", "{n} others", rest));
    if let Some(more) = &more {
        names.push(more);
    }
    let list = names.join(", ");
    let base = if facts.join_rule == JoinRule::KnockRestricted {
        gettext("Members of {spaces} can join. Other people can ask to join")
    } else {
        gettext("Members of {spaces} can join")
    };
    let line = base.replace("{spaces}", &list);
    if facts.in_allowed {
        format!("{line}. {}", gettext("You are in one of them"))
    } else {
        line
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct LivesFacts {
    pub room_id: String,
    pub creator: Option<String>,
    pub alias: Option<String>,
    pub alt_aliases: Vec<String>,
    pub listed_by: String,
    pub join_via: Vec<String>,
    pub room_version: Option<String>,
    pub bridges: Vec<String>,
    pub policy_server: bool,
}

const MAX_ALT_ALIASES: usize = 5;

pub(crate) fn lives(facts: &LivesFacts) -> Vec<Fact> {
    let mut out = Vec::new();
    if let Some(server) = made_on(&facts.room_id, facts.creator.as_deref()) {
        out.push(fact(gettext("Made on"), server));
    }
    if let Some(owner) = facts.alias.as_deref().and_then(server_of) {
        out.push(fact(gettext("Address owner"), owner.to_owned()));
    }
    let others: Vec<&str> = facts
        .alt_aliases
        .iter()
        .filter(|alias| Some(alias.as_str()) != facts.alias.as_deref())
        .take(MAX_ALT_ALIASES)
        .map(String::as_str)
        .collect();
    if !others.is_empty() {
        out.push(fact(gettext("Other addresses"), others.join(", ")));
    }
    if !facts.listed_by.is_empty() {
        out.push(fact(gettext("Listed by"), facts.listed_by.clone()));
    }
    if !facts.join_via.is_empty() {
        out.push(fact(gettext("Joins through"), facts.join_via.join(", ")));
    }
    if let Some(version) = facts.room_version.as_ref().filter(|v| !v.is_empty()) {
        out.push(fact(gettext("Room version"), version.clone()));
    }
    if !facts.bridges.is_empty() {
        out.push(fact(gettext("Bridged to"), facts.bridges.join(", ")));
    }
    if facts.policy_server {
        out.push(fact(
            gettext("Policy server"),
            gettext("A policy server checks each message"),
        ));
    }
    out
}

/// A version 12 room ID has no server name.
pub(crate) fn made_on(room_id: &str, creator: Option<&str>) -> Option<String> {
    server_of(room_id)
        .or_else(|| creator.and_then(server_of))
        .map(ToOwned::to_owned)
}

fn server_of(id: &str) -> Option<&str> {
    id.split_once(':')
        .map(|(_, server)| server)
        .filter(|server| !server.is_empty())
}

#[cfg(test)]
mod tests {
    use super::super::JoinRule;
    use super::{joining, lives, made_on, JoiningFacts, LivesFacts};

    fn titles(facts: &[super::Fact]) -> Vec<String> {
        facts.iter().map(|f| f.title.clone()).collect()
    }

    #[test]
    fn joining_always_offers_history_guests() {
        let lines = joining(&JoiningFacts::default());
        assert_eq!(titles(&lines), ["Who can join", "History", "Guests"]);
        assert_eq!(lines[0].value, JoinRule::Unknown.label());
    }

    #[test]
    fn joining_adds_encryption_retention() {
        let lines = joining(&JoiningFacts {
            join_rule: JoinRule::Public,
            encrypted: Some(true),
            world_readable: true,
            retention: Some("The homeserver drops a message after 7 days".to_owned()),
            ..JoiningFacts::default()
        });
        assert_eq!(
            titles(&lines),
            [
                "Who can join",
                "Encryption",
                "History",
                "Guests",
                "Messages kept"
            ]
        );
        assert_eq!(lines[1].value, "Messages are encrypted");
        assert_eq!(
            lines[2].value,
            "Anyone can read the history before they join"
        );
        let empty = joining(&JoiningFacts {
            retention: Some(String::new()),
            ..JoiningFacts::default()
        });
        assert!(!titles(&empty).contains(&"Messages kept".to_owned()));
    }

    #[test]
    fn restricted_rule_names_spaces_membership() {
        let mut facts = JoiningFacts {
            join_rule: JoinRule::Restricted,
            allowed_spaces: vec!["Rust".to_owned()],
            ..JoiningFacts::default()
        };
        assert_eq!(joining(&facts)[0].value, "Members of Rust can join");
        facts.in_allowed = true;
        assert_eq!(
            joining(&facts)[0].value,
            "Members of Rust can join. You are in one of them"
        );
        facts.join_rule = JoinRule::KnockRestricted;
        facts.in_allowed = false;
        assert_eq!(
            joining(&facts)[0].value,
            "Members of Rust can join. Other people can ask to join"
        );
    }

    #[test]
    fn many_spaces_list_three_count() {
        let facts = JoiningFacts {
            join_rule: JoinRule::Restricted,
            allowed_spaces: (1..=5).map(|n| format!("S{n}")).collect(),
            ..JoiningFacts::default()
        };
        assert_eq!(
            joining(&facts)[0].value,
            "Members of S1, S2, S3, 2 others can join"
        );
    }

    #[test]
    fn public_rule_ignores_spaces() {
        let facts = JoiningFacts {
            join_rule: JoinRule::Public,
            allowed_spaces: vec!["Rust".to_owned()],
            ..JoiningFacts::default()
        };
        assert_eq!(joining(&facts)[0].value, JoinRule::Public.label());
    }

    #[test]
    fn made_on_reads_id_creator() {
        assert_eq!(
            made_on("!a:old.org", Some("@x:other.org")).as_deref(),
            Some("old.org")
        );
        assert_eq!(
            made_on("!opaque12", Some("@x:other.org")).as_deref(),
            Some("other.org")
        );
        assert_eq!(made_on("!opaque12", None), None);
        assert_eq!(made_on("!opaque12", Some("@nocolon")), None);
        assert_eq!(made_on("!a:", None), None);
        assert_eq!(
            made_on("!a:example.org:8448", None).as_deref(),
            Some("example.org:8448")
        );
    }

    #[test]
    fn lives_omits_unknown_fields() {
        assert!(lives(&LivesFacts {
            room_id: "!opaque".to_owned(),
            ..LivesFacts::default()
        })
        .is_empty());
    }

    #[test]
    fn lives_lists_facts_in_order() {
        let lines = lives(&LivesFacts {
            room_id: "!a:made.org".to_owned(),
            creator: None,
            alias: Some("#rust:owner.org".to_owned()),
            alt_aliases: vec!["#rust:owner.org".to_owned(), "#rs:else.org".to_owned()],
            listed_by: "list.org".to_owned(),
            join_via: vec!["owner.org".to_owned(), "list.org".to_owned()],
            room_version: Some("11".to_owned()),
            bridges: vec!["IRC".to_owned()],
            policy_server: true,
        });
        assert_eq!(
            titles(&lines),
            [
                "Made on",
                "Address owner",
                "Other addresses",
                "Listed by",
                "Joins through",
                "Room version",
                "Bridged to",
                "Policy server"
            ]
        );
        assert_eq!(lines[2].value, "#rs:else.org", "main address shown");
        assert_eq!(lines[4].value, "owner.org, list.org");
    }
}
