use gettextrs::gettext;

use crate::matrix::FailedAction;

pub(super) fn words(
    action: FailedAction,
    error: &str,
    reason: Option<crate::domain::error_text::Reason>,
) -> String {
    let head = match action {
        FailedAction::React => gettext("Breve couldn't change the reaction."),
        FailedAction::Edit => gettext("Breve couldn't edit the message."),
        FailedAction::Delete => gettext("Breve couldn't delete the message."),
        FailedAction::Pin => gettext("Breve couldn't pin the message."),
        FailedAction::MarkUnread => gettext("Breve couldn't mark the conversation as unread."),
        FailedAction::Report => gettext("Breve couldn't send the report."),
        FailedAction::Send => gettext("Breve couldn't send the message."),
        FailedAction::Attachment => gettext("Breve couldn't send the file."),
        FailedAction::Voice => gettext("Breve couldn't send the voice message."),
        FailedAction::Sticker => gettext("Breve couldn't send the sticker."),
        FailedAction::Retry => gettext("Breve couldn't send the message again."),
        FailedAction::Discard => gettext("Breve couldn't discard the message."),
    };
    let failure = crate::domain::error_text::Failure {
        text: error.to_owned(),
        reason,
    };
    match failure.words() {
        Some(reason) => format!("{head} {reason}"),
        None => head,
    }
}

#[cfg(test)]
mod tests {
    use super::words;
    use crate::matrix::FailedAction;

    #[test]
    fn failure_names_action_and_reason() {
        let refused = words(FailedAction::Delete, "[403 / M_FORBIDDEN] no", None);
        assert!(refused.starts_with("Breve couldn't delete the message."));
        assert!(refused.contains("permission"), "{refused}");
        let banned = words(
            FailedAction::Send,
            "[403 / M_FORBIDDEN] You are banned here",
            None,
        );
        assert!(banned.ends_with("“You are banned here”"), "{banned}");

        let unknown = words(FailedAction::Report, "something odd", None);
        assert_eq!(unknown, "Breve couldn't send the report.");

        let typed = words(
            FailedAction::Send,
            "something odd",
            Some(crate::domain::error_text::Reason::RateLimited(None)),
        );
        assert!(typed.contains("Try again"), "{typed}");

        let all = [
            FailedAction::React,
            FailedAction::Edit,
            FailedAction::Delete,
            FailedAction::Pin,
            FailedAction::Report,
            FailedAction::Send,
            FailedAction::Attachment,
            FailedAction::Voice,
            FailedAction::Sticker,
            FailedAction::Retry,
            FailedAction::Discard,
        ];
        let heads: std::collections::HashSet<_> = all.iter().map(|a| words(*a, "", None)).collect();
        assert_eq!(heads.len(), all.len(), "shared heads");
    }
}
