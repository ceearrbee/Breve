use gettextrs::gettext;

use super::trust_text::learn_more;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Why {
    /// No reason is known, and the key may still arrive.
    Waiting,
    BeforeYouJoined,
    /// The key backup could decrypt it, or the sender shares keys only with verified
    /// devices, but this device is not verified.
    VerifyThisDevice,
    /// Older than this device, and the account has no backup.
    BackupOff,
    SenderDeviceUnverified,
    SenderIdentityChanged,
    Withheld,
    Damaged,
}

pub(crate) fn line(why: Why) -> String {
    let text = match why {
        Why::Waiting => gettext("You can't read this message on this device yet"),
        Why::BeforeYouJoined => gettext("Sent before you joined. You can't decrypt this message"),
        Why::VerifyThisDevice => gettext("Verify this device to read this message"),
        Why::BackupOff => {
            gettext("This message is older than this device, and your account has no key backup")
        }
        Why::SenderDeviceUnverified => {
            gettext("Message hidden because the sending device isn't verified")
        }
        Why::SenderIdentityChanged => {
            gettext("Message hidden because your verification of the sender no longer holds")
        }
        Why::Withheld => {
            gettext("The sender didn't share the key for this message with this device")
        }
        Why::Damaged => gettext("Couldn't decrypt this message because it arrived damaged"),
    };
    format!("🔒 {text}")
}

/// Label of the button under the message. It opens the Encryption page, or Encryption Explained
/// for [`learn_more`]. `None` when there is nothing to do or explain.
pub(crate) fn help(why: Why) -> Option<String> {
    match why {
        Why::Waiting => Some(gettext("Unlock Encrypted History…")),
        Why::VerifyThisDevice => Some(gettext("Verify This Device…")),
        Why::SenderDeviceUnverified | Why::SenderIdentityChanged => Some(learn_more()),
        Why::BeforeYouJoined | Why::BackupOff | Why::Withheld | Why::Damaged => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Why; 8] = [
        Why::Waiting,
        Why::BeforeYouJoined,
        Why::VerifyThisDevice,
        Why::BackupOff,
        Why::SenderDeviceUnverified,
        Why::SenderIdentityChanged,
        Why::Withheld,
        Why::Damaged,
    ];

    #[test]
    fn each_reason_has_own_line() {
        let lines: Vec<String> = ALL.iter().map(|why| line(*why)).collect();
        for (index, text) in lines.iter().enumerate() {
            assert!(text.starts_with("🔒 "), "{text}");
            assert!(!lines[index + 1..].contains(text), "{text} is not unique");
        }
    }

    #[test]
    fn fixable_or_trust_reason_offers_help() {
        assert!(help(Why::Waiting).is_some());
        assert_eq!(
            help(Why::VerifyThisDevice).as_deref(),
            Some("Verify This Device…")
        );
        for why in [Why::SenderDeviceUnverified, Why::SenderIdentityChanged] {
            assert_eq!(help(why), Some(learn_more()), "{why:?}");
        }
        for why in [
            Why::BeforeYouJoined,
            Why::BackupOff,
            Why::Withheld,
            Why::Damaged,
        ] {
            assert!(help(why).is_none(), "{why:?}");
        }
    }
}
