use gettextrs::gettext;
use matrix_sdk::ruma::events::room::member::MembershipState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InviteState {
    Open,
    Joined,
    Invited,
    Banned,
}

impl InviteState {
    pub(crate) fn of(membership: Option<&MembershipState>) -> Self {
        match membership {
            Some(MembershipState::Join) => Self::Joined,
            Some(MembershipState::Invite) => Self::Invited,
            Some(MembershipState::Ban) => Self::Banned,
            _ => Self::Open,
        }
    }

    pub(crate) fn open(self) -> bool {
        self == Self::Open
    }

    pub(crate) fn label(self) -> Option<String> {
        match self {
            Self::Open => None,
            Self::Joined => Some(gettext("In the room")),
            Self::Invited => Some(gettext("Invited")),
            Self::Banned => Some(gettext("Banned")),
        }
    }
}

pub(crate) fn offers_invite(
    can_invite: bool,
    direct: bool,
    space: bool,
    state: InviteState,
) -> bool {
    can_invite && !direct && !space && state.open()
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::events::room::member::MembershipState;

    use super::{offers_invite, InviteState};

    #[test]
    fn members_invitees_banned_no_invite() {
        assert_eq!(
            InviteState::of(Some(&MembershipState::Join)),
            InviteState::Joined
        );
        assert_eq!(
            InviteState::of(Some(&MembershipState::Invite)),
            InviteState::Invited
        );
        assert_eq!(
            InviteState::of(Some(&MembershipState::Ban)),
            InviteState::Banned
        );
        assert!(InviteState::of(Some(&MembershipState::Leave)).open());
        assert!(InviteState::of(None).open());
        assert!(InviteState::Open.label().is_none());
        assert!(InviteState::Banned.label().is_some());
    }

    #[test]
    fn invite_offered_only_where_allowed() {
        assert!(offers_invite(true, false, false, InviteState::Open));
        assert!(!offers_invite(false, false, false, InviteState::Open));
        assert!(
            !offers_invite(true, true, false, InviteState::Open),
            "a direct message"
        );
        assert!(
            !offers_invite(true, false, true, InviteState::Open),
            "a space"
        );
        assert!(!offers_invite(true, false, false, InviteState::Joined));
    }
}
