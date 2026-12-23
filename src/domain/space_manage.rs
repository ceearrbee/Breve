use gettextrs::gettext;
use std::collections::BTreeMap;

use crate::domain::directory::JoinRule;
use crate::support::i18n::ngettext;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Mark {
    Power,
    Member,
    Muted,
    Invited,
    Banned,
}

impl Mark {
    /// Color is never the only cue.
    pub(crate) fn shape(self) -> &'static str {
        match self {
            Self::Power => "◆",
            Self::Member => "●",
            Self::Muted => "◐",
            Self::Invited => "○",
            Self::Banned => "⊘",
        }
    }

    pub(crate) fn words(self) -> String {
        match self {
            Self::Power => gettext("power"),
            Self::Member => gettext("member"),
            Self::Muted => gettext("muted"),
            Self::Invited => gettext("invited"),
            Self::Banned => gettext("banned"),
        }
    }

    fn is_in(self) -> bool {
        matches!(self, Self::Power | Self::Member | Self::Muted)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BanFact {
    pub user: String,
    pub by: String,
    pub reason: Option<String>,
    pub ts_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RoomFacts {
    pub id: String,
    pub name: String,
    pub member_total: u64,
    pub join: JoinRule,
    pub encrypted: Option<bool>,
    pub version: Option<String>,
    pub can_ban: bool,
    /// When false, `marks` and `bans` are empty.
    pub members_read: bool,
    /// At or above the user's own power level.
    pub outranks: std::collections::BTreeSet<String>,
    /// By user ID, with the display name.
    pub marks: BTreeMap<String, (String, Mark)>,
    pub bans: Vec<BanFact>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Why {
    BannedAndIn {
        banned: Vec<String>,
        member: Vec<String>,
    },
    OnList {
        list: String,
        member: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Check {
    pub user: String,
    pub name: String,
    pub why: Why,
}

/// `list_of` returns the list that names a user.
pub(crate) fn to_check(
    rooms: &[RoomFacts],
    list_of: impl Fn(&str) -> Option<String>,
) -> Vec<Check> {
    let mut by_user: BTreeMap<String, (String, Vec<String>, Vec<String>)> = BTreeMap::new();
    for room in rooms {
        for (user, (name, mark)) in &room.marks {
            let entry = by_user
                .entry(user.clone())
                .or_insert_with(|| (name.clone(), Vec::new(), Vec::new()));
            if *mark == Mark::Banned {
                entry.1.push(room.name.clone());
            } else if mark.is_in() {
                entry.2.push(room.name.clone());
            }
        }
    }
    let mut out: Vec<Check> = by_user
        .into_iter()
        .filter_map(|(user, (name, banned, member))| {
            if member.is_empty() {
                return None;
            }
            let why = if banned.is_empty() {
                Why::OnList {
                    list: list_of(&user)?,
                    member,
                }
            } else {
                Why::BannedAndIn { banned, member }
            };
            Some(Check { user, name, why })
        })
        .collect();
    out.sort_by_cached_key(|check| check.name.to_lowercase());
    out
}

pub(crate) fn why_line(why: &Why) -> String {
    let rooms = |list: &[String]| {
        if list.len() == 1 {
            list[0].clone()
        } else {
            gettext("{count} rooms").replace("{count}", &list.len().to_string())
        }
    };
    match why {
        Why::BannedAndIn { banned, member } => gettext("Banned in {banned}. Member of {member}.")
            .replace("{banned}", &rooms(banned))
            .replace("{member}", &rooms(member)),
        Why::OnList { list, member } => gettext("On the ban list {list}. Member of {member}.")
            .replace("{list}", list)
            .replace("{member}", &rooms(member)),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Risk {
    NotEncrypted,
    AnyoneCanJoin,
}

impl Risk {
    pub(crate) fn words(self) -> String {
        match self {
            Self::NotEncrypted => gettext("Not encrypted"),
            Self::AnyoneCanJoin => gettext("Anyone can join"),
        }
    }
}

pub(crate) fn risks(room: &RoomFacts) -> Vec<Risk> {
    let mut out = Vec::new();
    if room.encrypted == Some(false) {
        out.push(Risk::NotEncrypted);
    }
    if room.join == JoinRule::Public {
        out.push(Risk::AnyoneCanJoin);
    }
    out
}

pub(crate) fn cell_name(person: &str, room: &str, mark: Option<Mark>) -> String {
    let state = mark.map_or_else(|| gettext("not in the room"), Mark::words);
    format!("{person}, {room}: {state}")
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct BanTargets {
    /// Room IDs.
    pub can: Vec<String>,
    /// Room names.
    pub cannot: Vec<String>,
    /// Names of rooms whose member list did not load.
    pub unread: Vec<String>,
}

pub(crate) fn ban_targets(rooms: &[RoomFacts], user: &str) -> BanTargets {
    let mut out = BanTargets::default();
    let open = rooms.iter().filter(|room| {
        room.marks
            .get(user)
            .is_none_or(|(_, mark)| *mark != Mark::Banned)
    });
    for room in open {
        // Power levels give `can_ban`. Only the `outranks` set needs the member list.
        if !room.can_ban || room.outranks.contains(user) {
            out.cannot.push(room.name.clone());
        } else if !room.members_read {
            out.unread.push(room.name.clone());
        } else {
            out.can.push(room.id.clone());
        }
    }
    out
}

pub(crate) fn ban_body(name: &str, to: &BanTargets) -> String {
    if to.cannot.is_empty() && to.unread.is_empty() {
        return ngettext(
            "This will ban {name} from {n} room.",
            "This will ban {name} from {n} rooms.",
            to.can.len(),
        )
        .replace("{name}", name);
    }
    let mut body = ngettext(
        "You can ban in {n} room.",
        "You can ban in {n} rooms.",
        to.can.len(),
    );
    if !to.cannot.is_empty() {
        body.push(' ');
        body.push_str(
            &gettext("You can't ban in: {rooms}.").replace("{rooms}", &to.cannot.join(", ")),
        );
    }
    if !to.unread.is_empty() {
        body.push(' ');
        body.push_str(
            &ngettext(
                "Couldn't load the member list for: {rooms}.",
                "Couldn't load member lists for: {rooms}.",
                to.unread.len(),
            )
            .replace("{rooms}", &to.unread.join(", ")),
        );
    }
    body
}

/// `failed` rooms count toward `total` but not `checked`.
pub(crate) fn checked_line(checked: usize, total: usize, failed: usize) -> String {
    if failed > 0 {
        let mut line = ngettext(
            "Checked {checked} of {total} room. Failed to load member list for {failed}.",
            "Checked {checked} of {total} rooms. Failed to load member lists for {failed}.",
            total,
        )
        .replace("{checked}", &checked.to_string())
        .replace("{total}", &total.to_string())
        .replace("{failed}", &failed.to_string());
        let not_in = total.saturating_sub(checked + failed);
        if not_in > 0 {
            line.push(' ');
            line.push_str(
                &gettext("You are not in {count} of them, so their members aren't visible.")
                    .replace("{count}", &not_in.to_string()),
            );
        }
        return line;
    }
    if checked >= total {
        return ngettext("Checked {n} room.", "Checked all {n} rooms.", total);
    }
    ngettext(
        "Checked {checked} of {total} room. You are not in it, so its members aren't visible.",
        "Checked {checked} of {total} rooms. You are not in the others, so their members aren't visible.",
        total,
    )
    .replace("{checked}", &checked.to_string())
    .replace("{total}", &total.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(id: &str, name: &str, marks: &[(&str, Mark)], can_ban: bool) -> RoomFacts {
        RoomFacts {
            id: id.to_owned(),
            name: name.to_owned(),
            member_total: 10,
            join: JoinRule::Invite,
            encrypted: Some(true),
            version: Some("11".to_owned()),
            can_ban,
            members_read: true,
            outranks: std::collections::BTreeSet::default(),
            marks: marks
                .iter()
                .map(|(user, mark)| ((*user).to_owned(), ((*user).to_owned(), *mark)))
                .collect(),
            bans: Vec::new(),
        }
    }

    #[test]
    fn banned_member_elsewhere_needs_check() {
        let rooms = vec![
            room(
                "!d",
                "Dice",
                &[
                    ("@spam:example.org", Mark::Banned),
                    ("@alice:example.org", Mark::Power),
                ],
                true,
            ),
            room(
                "!b",
                "Board",
                &[
                    ("@spam:example.org", Mark::Member),
                    ("@alice:example.org", Mark::Member),
                ],
                true,
            ),
            room("!l", "Lore", &[("@gone:example.org", Mark::Banned)], true),
        ];
        let checks = to_check(&rooms, |_| None);
        assert_eq!(checks.len(), 1, "banned-only user skipped");
        assert_eq!(checks[0].user, "@spam:example.org");
        assert_eq!(
            checks[0].why,
            Why::BannedAndIn {
                banned: vec!["Dice".to_owned()],
                member: vec!["Board".to_owned()],
            }
        );
    }

    #[test]
    fn ban_list_member_needs_check() {
        let rooms = vec![room(
            "!d",
            "Dice",
            &[("@xer:example.org", Mark::Member)],
            true,
        )];
        let checks = to_check(&rooms, |user| {
            (user == "@xer:example.org").then(|| "Community Bans".to_owned())
        });
        assert_eq!(
            checks[0].why,
            Why::OnList {
                list: "Community Bans".to_owned(),
                member: vec!["Dice".to_owned()],
            }
        );
        assert!(why_line(&checks[0].why).contains("Community Bans"));
    }

    #[test]
    fn risk_is_absolute() {
        let mut open = room("!b", "Board", &[], true);
        assert!(risks(&open).is_empty());
        open.encrypted = Some(false);
        open.join = JoinRule::Public;
        assert_eq!(risks(&open), [Risk::NotEncrypted, Risk::AnyoneCanJoin]);
        open.encrypted = None;
        assert_eq!(
            risks(&open),
            [Risk::AnyoneCanJoin],
            "unknown state, no claim"
        );
    }

    #[test]
    fn marks_have_shapes_cell_names() {
        let shapes: std::collections::HashSet<&str> = [
            Mark::Power,
            Mark::Member,
            Mark::Muted,
            Mark::Invited,
            Mark::Banned,
        ]
        .map(Mark::shape)
        .into();
        assert_eq!(shapes.len(), 5);
        assert_eq!(
            cell_name("spamcat", "Dice Rollers", Some(Mark::Banned)),
            "spamcat, Dice Rollers: banned"
        );
        assert_eq!(cell_name("Jo", "Lore", None), "Jo, Lore: not in the room");
    }

    #[test]
    fn ban_targets_rooms_with_power() {
        let rooms = vec![
            room("!d", "Dice", &[("@spam:example.org", Mark::Banned)], true),
            room("!b", "Board", &[("@spam:example.org", Mark::Member)], true),
            room("!m", "Moderators", &[], false),
            room("!l", "Lore", &[], true),
        ];
        let to = ban_targets(&rooms, "@spam:example.org");
        assert_eq!(to.can, ["!b", "!l"], "banned room excluded");
        assert_eq!(to.cannot, ["Moderators"]);
        assert_eq!(
            ban_body("Spam", &to),
            "You can ban in 2 rooms. You can't ban in: Moderators."
        );
    }

    // The homeserver refuses a ban of a user at the same power level or higher.
    #[test]
    fn ban_targets_split_can_cannot() {
        let mut board = room("!b", "Board", &[("@admin:example.org", Mark::Power)], true);
        board.outranks.insert("@admin:example.org".to_owned());
        let lore = room("!l", "Lore", &[("@admin:example.org", Mark::Member)], true);
        let to = ban_targets(&[board.clone(), lore.clone()], "@admin:example.org");
        assert_eq!(to.can, ["!l"]);
        assert_eq!(to.cannot, ["Board"]);
        let mut unread = room("!u", "Unread", &[], true);
        unread.members_read = false;
        let to = ban_targets(&[unread, lore], "@admin:example.org");
        assert_eq!(to.can, ["!l"], "unread room, unknown levels");
        assert!(to.cannot.is_empty(), "failed read, no lack");
        assert_eq!(to.unread, ["Unread"]);
        assert_eq!(
            ban_body("Admin", &to),
            "You can ban in 1 room. Couldn't load the member list for: Unread."
        );
        let mut weak = room("!w", "Weak", &[], false);
        weak.members_read = false;
        let to = ban_targets(&[weak], "@admin:example.org");
        assert_eq!(to.cannot, ["Weak"], "no without the list");
        assert_eq!(
            ban_body("Admin", &ban_targets(&[board], "@other:example.org")),
            "This will ban Admin from 1 room."
        );
    }

    #[test]
    fn checked_line_states_unchecked_rooms() {
        assert!(checked_line(11, 14, 0).starts_with("Checked 11 of 14 rooms."));
        assert_eq!(checked_line(3, 3, 0), "Checked all 3 rooms.");
        assert_eq!(checked_line(1, 1, 0), "Checked 1 room.");
        assert!(checked_line(0, 1, 0).starts_with("Checked 0 of 1 room."));
        let failed = checked_line(2, 3, 1);
        assert!(failed.starts_with("Checked 2 of 3 rooms."), "{failed}");
        assert!(failed.contains("Failed to load member list"), "{failed}");
        let both = checked_line(2, 4, 1);
        assert!(both.contains("You are not in 1 of them"), "{both}");
    }
}
