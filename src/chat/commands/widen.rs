use super::super::slash::SlashAction;
use super::{parse_directory, parse_history, parse_join_rule};
use crate::domain::widen::{Widening, Words};

pub(in crate::chat) fn words(action: &SlashAction) -> Option<Words> {
    let widening = match action {
        SlashAction::JoinRule(rule) => Widening::of_join(&parse_join_rule(rule).ok()?),
        SlashAction::HistoryVisibility(value) => Widening::of_history(&parse_history(value).ok()?),
        SlashAction::DirectoryVisibility(value) => {
            Widening::of_directory(&parse_directory(value).ok()?)
        }
        _ => None,
    }?;
    Some(crate::domain::widen::words(widening))
}

pub(in crate::chat) fn opens_room(action: &SlashAction) -> bool {
    let requests = matches!(action, SlashAction::JoinRule(rule)
        if parse_join_rule(rule) == Ok(matrix_sdk::ruma::events::room::join_rules::JoinRule::Knock));
    requests || words(action).is_some()
}

#[cfg(test)]
mod tests {
    use super::words;
    use crate::chat::slash::{parse_slash, SlashAction, SlashResult};

    fn action(line: &str) -> SlashAction {
        match parse_slash(line) {
            Some(SlashResult::Action(action)) => action,
            other => panic!("expected an action, got {other:?}"),
        }
    }

    #[test]
    fn widening_command_asks_first() {
        for line in [
            "/joinrule public",
            "/joinrule PUBLIC",
            "/historyvisibility world_readable",
            "/directoryvisibility public",
        ] {
            assert!(words(&action(line)).is_some(), "{line}");
        }
        for line in [
            "/joinrule invite",
            "/joinrule knock",
            "/joinrule nonsense",
            "/historyvisibility joined",
            "/historyvisibility shared",
            "/directoryvisibility private",
            "/topic x",
        ] {
            assert!(words(&action(line)).is_none(), "{line}");
        }
    }

    #[test]
    fn each_widening_has_words() {
        let headings: std::collections::BTreeSet<String> = [
            "/joinrule public",
            "/historyvisibility world_readable",
            "/directoryvisibility public",
        ]
        .into_iter()
        .filter_map(|line| words(&action(line)))
        .inspect(|words| assert!(!words.body.is_empty() && !words.verb.is_empty()))
        .map(|words| words.heading)
        .collect();
        assert_eq!(headings.len(), 3);
    }
}
