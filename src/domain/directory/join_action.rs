use gettextrs::gettext;
use std::collections::HashSet;

use super::{JoinRule, Membership};

#[derive(Debug, Clone, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts, not a state"
)]
pub(crate) struct JoinFacts {
    pub join_rule: JoinRule,
    pub membership: Option<Membership>,
    pub joined: bool,
    pub flagged: bool,
    pub replacement: Option<String>,
    pub is_space: bool,
    pub allowed_rooms: Vec<String>,
    pub joined_rooms: HashSet<String>,
    pub knocked: bool,
}

impl JoinFacts {
    pub(crate) fn in_allowed_room(&self) -> bool {
        self.allowed_rooms
            .iter()
            .any(|room| self.joined_rooms.contains(room))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Primary {
    Open,
    Join,
    JoinSpace,
    JoinAgain,
    AskToJoin,
    Asked,
    AcceptInvite,
    GoToNewRoom(String),
    Banned,
    NeedsInvite,
    NeedsSpace,
}

impl Primary {
    pub(crate) fn label(&self) -> String {
        match self {
            Self::Open => gettext("Open"),
            Self::Join => gettext("Join"),
            Self::JoinSpace => gettext("Join Space"),
            Self::JoinAgain => gettext("Join Again"),
            Self::AskToJoin => gettext("Ask to Join"),
            Self::Asked => gettext("Request Sent"),
            Self::AcceptInvite => gettext("Accept Invite"),
            Self::GoToNewRoom(_) => gettext("Go to New Room"),
            Self::Banned => gettext("Banned"),
            Self::NeedsInvite => gettext("Needs an Invite"),
            Self::NeedsSpace => gettext("Needs a Space"),
        }
    }

    pub(crate) fn enabled(&self) -> bool {
        !matches!(
            self,
            Self::Asked | Self::Banned | Self::NeedsInvite | Self::NeedsSpace
        )
    }

    pub(crate) fn reason(&self) -> Option<String> {
        Some(match self {
            Self::Asked => gettext("Request sent. Waiting for a member to approve it."),
            Self::Banned => gettext("You are banned from this room."),
            Self::NeedsInvite => gettext("You need an invite from a member."),
            Self::NeedsSpace => {
                gettext("Only members of a listed space can join, and you aren't in any of them.")
            }
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct JoinPlan {
    pub primary: Primary,
    pub confirm_first: bool,
    pub join_old_room: bool,
}

pub(crate) fn plan(facts: &JoinFacts) -> JoinPlan {
    let primary = primary(facts);
    let join_old_room = matches!(primary, Primary::GoToNewRoom(_)) && can_join(facts);
    JoinPlan {
        confirm_first: facts.flagged && primary.enabled() && primary != Primary::Open,
        join_old_room,
        primary,
    }
}

fn primary(facts: &JoinFacts) -> Primary {
    if facts.joined || facts.membership == Some(Membership::Join) {
        return Primary::Open;
    }
    match facts.membership {
        Some(Membership::Ban) => return Primary::Banned,
        Some(Membership::Invite) => return Primary::AcceptInvite,
        Some(Membership::Knock) => return Primary::Asked,
        _ if facts.knocked => return Primary::Asked,
        _ => {}
    }
    if let Some(new_room) = &facts.replacement {
        return Primary::GoToNewRoom(new_room.clone());
    }
    let by_rule = by_rule(facts);
    if facts.membership == Some(Membership::Leave)
        && matches!(by_rule, Primary::Join | Primary::JoinSpace)
    {
        return Primary::JoinAgain;
    }
    by_rule
}

fn by_rule(facts: &JoinFacts) -> Primary {
    let join = if facts.is_space {
        Primary::JoinSpace
    } else {
        Primary::Join
    };
    match facts.join_rule {
        // An unknown rule tries anyway. The homeserver decides.
        JoinRule::Public | JoinRule::Unknown => join,
        JoinRule::Restricted | JoinRule::KnockRestricted if facts.in_allowed_room() => join,
        JoinRule::Invite => Primary::NeedsInvite,
        JoinRule::Knock | JoinRule::KnockRestricted => Primary::AskToJoin,
        JoinRule::Restricted => Primary::NeedsSpace,
    }
}

fn can_join(facts: &JoinFacts) -> bool {
    matches!(by_rule(facts), Primary::Join | Primary::JoinSpace)
}

#[cfg(test)]
mod tests {
    use super::super::{JoinRule, Membership};
    use super::{plan, JoinFacts, Primary};

    fn facts(rule: JoinRule) -> JoinFacts {
        JoinFacts {
            join_rule: rule,
            ..JoinFacts::default()
        }
    }

    #[test]
    fn each_rule_gives_its_button() {
        for (rule, primary) in [
            (JoinRule::Public, Primary::Join),
            (JoinRule::Unknown, Primary::Join),
            (JoinRule::Invite, Primary::NeedsInvite),
            (JoinRule::Knock, Primary::AskToJoin),
            (JoinRule::Restricted, Primary::NeedsSpace),
            (JoinRule::KnockRestricted, Primary::AskToJoin),
        ] {
            assert_eq!(plan(&facts(rule)).primary, primary, "{rule:?}");
        }
    }

    #[test]
    fn space_says_join_space() {
        let mut space = facts(JoinRule::Public);
        space.is_space = true;
        assert_eq!(plan(&space).primary, Primary::JoinSpace);
    }

    #[test]
    fn restricted_room_admits_space_member() {
        let mut restricted = facts(JoinRule::Restricted);
        restricted.allowed_rooms = vec![
            "!space:example.org".to_owned(),
            "!other:example.org".to_owned(),
        ];
        assert_eq!(plan(&restricted).primary, Primary::NeedsSpace);
        restricted
            .joined_rooms
            .insert("!unrelated:example.org".to_owned());
        assert_eq!(plan(&restricted).primary, Primary::NeedsSpace);
        restricted
            .joined_rooms
            .insert("!other:example.org".to_owned());
        assert_eq!(plan(&restricted).primary, Primary::Join);

        let mut knock = facts(JoinRule::KnockRestricted);
        knock.allowed_rooms = vec!["!space:example.org".to_owned()];
        assert_eq!(plan(&knock).primary, Primary::AskToJoin);
        knock.joined_rooms.insert("!space:example.org".to_owned());
        assert_eq!(plan(&knock).primary, Primary::Join);
    }

    #[test]
    fn membership_wins_over_rule() {
        let mut room = facts(JoinRule::Public);
        room.membership = Some(Membership::Ban);
        assert_eq!(plan(&room).primary, Primary::Banned);
        room.membership = Some(Membership::Invite);
        assert_eq!(plan(&room).primary, Primary::AcceptInvite);
        room.membership = Some(Membership::Knock);
        assert_eq!(plan(&room).primary, Primary::Asked);
        room.membership = Some(Membership::Join);
        assert_eq!(plan(&room).primary, Primary::Open);
    }

    #[test]
    fn left_user_rejoins_if_allowed() {
        let mut room = facts(JoinRule::Public);
        room.membership = Some(Membership::Leave);
        assert_eq!(plan(&room).primary, Primary::JoinAgain);
        let mut closed = facts(JoinRule::Invite);
        closed.membership = Some(Membership::Leave);
        assert_eq!(plan(&closed).primary, Primary::NeedsInvite);
    }

    #[test]
    fn knock_reports_asked_without_summary() {
        let mut room = facts(JoinRule::Knock);
        room.knocked = true;
        assert_eq!(plan(&room).primary, Primary::Asked);
        room.membership = Some(Membership::Ban);
        assert_eq!(plan(&room).primary, Primary::Banned);
        room.membership = Some(Membership::Invite);
        assert_eq!(
            plan(&room).primary,
            Primary::AcceptInvite,
            "a later invite wins"
        );
    }

    #[test]
    fn joined_room_open_no_confirmation() {
        let mut room = facts(JoinRule::Invite);
        room.joined = true;
        room.flagged = true;
        let plan = plan(&room);
        assert_eq!(plan.primary, Primary::Open);
        assert!(!plan.confirm_first, "Open joins nothing");
    }

    #[test]
    fn replaced_room_routes_to_successor() {
        let mut room = facts(JoinRule::Public);
        room.replacement = Some("!new:example.org".to_owned());
        let open = plan(&room);
        assert_eq!(
            open.primary,
            Primary::GoToNewRoom("!new:example.org".to_owned())
        );
        assert!(open.join_old_room);

        let mut closed = facts(JoinRule::Invite);
        closed.replacement = Some("!new:example.org".to_owned());
        assert!(!plan(&closed).join_old_room);
    }

    #[test]
    fn flagged_room_asks_before_join() {
        let mut room = facts(JoinRule::Public);
        room.flagged = true;
        assert!(plan(&room).confirm_first);

        let mut replaced = room.clone();
        replaced.replacement = Some("!new:example.org".to_owned());
        assert!(plan(&replaced).confirm_first, "replaced room still asks");

        let mut banned = room.clone();
        banned.membership = Some(Membership::Ban);
        assert!(!plan(&banned).confirm_first);

        let mut knock = facts(JoinRule::Knock);
        knock.flagged = true;
        assert!(plan(&knock).confirm_first, "knock reaches room too");

        let mut moved = facts(JoinRule::Public);
        moved.flagged = true;
        moved.replacement = Some("!new:example.org".to_owned());
        assert!(plan(&moved).confirm_first, "new room asks too");
    }

    #[test]
    fn disabled_button_explains_why() {
        for off in [
            Primary::Asked,
            Primary::Banned,
            Primary::NeedsInvite,
            Primary::NeedsSpace,
        ] {
            assert!(!off.enabled());
            assert!(off.reason().is_some());
        }
        for on in [
            Primary::Open,
            Primary::Join,
            Primary::JoinSpace,
            Primary::JoinAgain,
            Primary::AskToJoin,
            Primary::AcceptInvite,
            Primary::GoToNewRoom("!n:example.org".to_owned()),
        ] {
            assert!(on.enabled());
            assert!(on.reason().is_none());
            assert!(!on.label().is_empty());
        }
    }
}
