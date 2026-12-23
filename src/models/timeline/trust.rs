use gettextrs::gettext;
use matrix_sdk_ui::timeline::{
    EventTimelineItem, TimelineEventShieldState, TimelineEventShieldStateCode,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, glib::Enum)]
#[enum_type(name = "BreveTrust")]
pub enum Trust {
    #[default]
    None,
    NotGuaranteed,
    UnknownDevice,
    UnsignedDevice,
    UnverifiedIdentity,
    IdentityReset,
    MismatchedSender,
    NotEncrypted,
}

impl Trust {
    /// `NotGuaranteed` isn't a warning and only gets an icon: history restored from the backup has
    /// it on every message.
    pub(crate) fn is_warning(self) -> bool {
        !matches!(self, Self::None | Self::NotGuaranteed)
    }

    pub(crate) fn words(self) -> Option<String> {
        Some(match self {
            Self::None => return None,
            Self::NotGuaranteed => gettext(
                "Breve can't confirm who sent this message. That's common for older messages.",
            ),
            Self::UnknownDevice => {
                gettext("This message came from a device that is unknown or was removed")
            }
            Self::UnsignedDevice => {
                gettext("The sender hasn't verified the device they sent this from")
            }
            Self::UnverifiedIdentity => gettext("You haven't verified the sender"),
            Self::IdentityReset => {
                gettext("Your earlier verification of the sender no longer holds")
            }
            Self::MismatchedSender => gettext("This message may not really be from this sender"),
            Self::NotEncrypted => gettext("This message wasn't encrypted"),
        })
    }
}

pub(super) fn trust_of(event: &EventTimelineItem) -> Trust {
    classify_trust(event.get_shield(false))
}

/// Matches on the code and ignores the color, as the lax mode makes only
/// [`Trust::NotGuaranteed`] grey.
pub(crate) fn classify_trust(shield: TimelineEventShieldState) -> Trust {
    use TimelineEventShieldStateCode as Code;
    let (TimelineEventShieldState::Red { code } | TimelineEventShieldState::Grey { code }) = shield
    else {
        return Trust::None;
    };
    match code {
        Code::AuthenticityNotGuaranteed => Trust::NotGuaranteed,
        Code::UnknownDevice => Trust::UnknownDevice,
        Code::UnsignedDevice => Trust::UnsignedDevice,
        Code::UnverifiedIdentity => Trust::UnverifiedIdentity,
        Code::VerificationViolation => Trust::IdentityReset,
        Code::MismatchedSender => Trust::MismatchedSender,
        Code::SentInClear => Trust::NotEncrypted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TimelineEventShieldStateCode as Code;

    const CODES: [Code; 7] = [
        Code::AuthenticityNotGuaranteed,
        Code::UnknownDevice,
        Code::UnsignedDevice,
        Code::UnverifiedIdentity,
        Code::VerificationViolation,
        Code::MismatchedSender,
        Code::SentInClear,
    ];

    #[test]
    fn no_shield_is_no_mark() {
        assert_eq!(classify_trust(TimelineEventShieldState::None), Trust::None);
        assert!(!Trust::None.is_warning());
        assert_eq!(Trust::None.words(), None);
    }

    #[test]
    fn code_decides_not_color() {
        for code in CODES {
            let red = classify_trust(TimelineEventShieldState::Red { code });
            let grey = classify_trust(TimelineEventShieldState::Grey { code });
            assert_eq!(red, grey, "{code:?}");
            assert_ne!(red, Trust::None, "{code:?}");
        }
    }

    #[test]
    fn each_trust_code_own_mark() {
        let marks: Vec<Trust> = CODES
            .into_iter()
            .map(|code| classify_trust(TimelineEventShieldState::Red { code }))
            .collect();
        let mut words: Vec<String> = marks.iter().filter_map(|mark| mark.words()).collect();
        assert_eq!(words.len(), CODES.len());
        words.sort();
        words.dedup();
        assert_eq!(words.len(), CODES.len(), "distinct words");
    }

    #[test]
    fn backup_key_is_not_warning() {
        assert!(!Trust::NotGuaranteed.is_warning());
        for mark in [
            Trust::UnknownDevice,
            Trust::UnsignedDevice,
            Trust::UnverifiedIdentity,
            Trust::IdentityReset,
            Trust::MismatchedSender,
            Trust::NotEncrypted,
        ] {
            assert!(mark.is_warning(), "{mark:?}");
        }
    }
}
