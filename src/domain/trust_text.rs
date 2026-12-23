use gettextrs::gettext;

/// `key` is the target of `app.explain-encryption`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Topic {
    Rooms,
    People,
    Devices,
    RecoveryKey,
    Warnings,
}

impl Topic {
    pub(crate) const ALL: [Self; 5] = [
        Self::Rooms,
        Self::People,
        Self::Devices,
        Self::RecoveryKey,
        Self::Warnings,
    ];

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Rooms => "rooms",
            Self::People => "people",
            Self::Devices => "devices",
            Self::RecoveryKey => "recovery-key",
            Self::Warnings => "warnings",
        }
    }

    pub(crate) fn from_key(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|topic| topic.key() == key)
            .unwrap_or(Self::Rooms)
    }

    pub(crate) fn index(self) -> u32 {
        self as u32
    }

    pub(crate) fn title(self) -> String {
        match self {
            Self::Rooms => gettext("Encrypted Rooms"),
            Self::People => gettext("Verified People"),
            Self::Devices => gettext("Your Devices"),
            Self::RecoveryKey => gettext("Your Recovery Key"),
            Self::Warnings => gettext("Warnings Under Messages"),
        }
    }

    pub(crate) fn body(self) -> String {
        match self {
            Self::Rooms => gettext(
                "In an encrypted room, only the people in the room can read new messages. \
                 Your homeserver passes them on but can't read them. \
                 In a room that isn't encrypted, the homeservers can read them too.",
            ),
            Self::People => gettext(
                "Verifying someone proves that their account really belongs to them. \
                 You compare a few emoji with them, in person or on a call. \
                 After that, Breve warns you if their account's encryption ever changes.",
            ),
            Self::Devices => gettext(
                "Each phone or computer you sign in on is a device. \
                 Verify each new device from one you already use, so your contacts know it's yours. \
                 Sign out of any device you don't recognize.",
            ),
            Self::RecoveryKey => gettext(
                "With key backup on, your recovery key unlocks your encrypted messages on a new device, \
                 even if you lose all your others. \
                 Keep it somewhere safe, away from your computer.",
            ),
            Self::Warnings => gettext(
                "A warning under a message means Breve couldn't confirm who sent it, or that it was encrypted. \
                 Often the sender has a new device they haven't verified yet. \
                 If your verification no longer holds, or the message may not be from them, \
                 ask them another way before you trust it.",
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, glib::Enum)]
#[enum_type(name = "BreveRoomLock")]
pub enum RoomLock {
    /// Not synced yet. It shows no mark.
    #[default]
    Unknown,
    Encrypted,
    Open,
}

impl From<Option<bool>> for RoomLock {
    fn from(encrypted: Option<bool>) -> Self {
        match encrypted {
            None => Self::Unknown,
            Some(true) => Self::Encrypted,
            Some(false) => Self::Open,
        }
    }
}

impl RoomLock {
    pub(crate) fn icon(self) -> Option<&'static str> {
        match self {
            Self::Unknown => None,
            Self::Encrypted => Some("channel-secure-symbolic"),
            Self::Open => Some("channel-insecure-symbolic"),
        }
    }

    pub(crate) fn label(self) -> Option<String> {
        match self {
            Self::Unknown => None,
            Self::Encrypted => Some(gettext("Encrypted")),
            Self::Open => Some(gettext("Not encrypted")),
        }
    }

    pub(crate) fn meaning(self) -> Option<String> {
        match self {
            Self::Unknown => None,
            Self::Encrypted => Some(gettext(
                "Only the people in this conversation can read new messages.",
            )),
            Self::Open => Some(gettext(
                "The homeservers in this conversation can read new messages.",
            )),
        }
    }
}

pub(crate) fn verified_line(verified: usize, others: usize) -> Option<String> {
    match (verified, others) {
        (_, 0) => None,
        (done, all) if done >= all => Some(gettext("You verified everyone here.")),
        (0, _) => Some(gettext("You haven't verified anyone here.")),
        (done, all) => Some(
            gettext("You verified {done} of {all} people here.")
                .replace("{done}", &done.to_string())
                .replace("{all}", &all.to_string()),
        ),
    }
}

pub(crate) fn learn_more() -> String {
    gettext("What does this mean?")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topic_keys_round_trip() {
        for topic in Topic::ALL {
            assert_eq!(Topic::from_key(topic.key()), topic);
        }
        assert_eq!(Topic::from_key("nonsense"), Topic::Rooms);
    }

    #[test]
    fn topic_index_follows_order() {
        let indexes: Vec<u32> = Topic::ALL.iter().map(|topic| topic.index()).collect();
        assert_eq!(indexes, vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn each_topic_own_words() {
        let mut titles: Vec<String> = Topic::ALL.iter().map(|topic| topic.title()).collect();
        let mut bodies: Vec<String> = Topic::ALL.iter().map(|topic| topic.body()).collect();
        titles.sort();
        titles.dedup();
        bodies.sort();
        bodies.dedup();
        assert_eq!(titles.len(), 5);
        assert_eq!(bodies.len(), 5);
        assert!(bodies.iter().all(|body| body.matches(". ").count() <= 2));
    }

    #[test]
    fn unknown_lock_claims_nothing() {
        let unknown = RoomLock::from(None);
        assert_eq!(unknown.icon(), None);
        assert_eq!(unknown.label(), None);
        assert_eq!(unknown.meaning(), None);
    }

    #[test]
    fn lock_names_both_states() {
        let (on, off) = (RoomLock::from(Some(true)), RoomLock::from(Some(false)));
        assert_eq!(on.label().as_deref(), Some("Encrypted"));
        assert_eq!(off.label().as_deref(), Some("Not encrypted"));
        assert_ne!(on.icon(), off.icon());
        assert_ne!(on.meaning(), off.meaning());
    }

    #[test]
    fn verified_line_counts() {
        assert_eq!(verified_line(0, 0), None);
        assert_eq!(verified_line(3, 0), None);
        assert_eq!(
            verified_line(2, 2).as_deref(),
            Some("You verified everyone here.")
        );
        assert_eq!(
            verified_line(0, 4).as_deref(),
            Some("You haven't verified anyone here.")
        );
        assert_eq!(
            verified_line(1, 4).as_deref(),
            Some("You verified 1 of 4 people here.")
        );
    }
}
