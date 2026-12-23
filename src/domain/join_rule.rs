//! Which join rules each room version supports. Knock needs room version 7, joining through
//! a space (`restricted`) needs 8, and both together (`knock_restricted`) need 10.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum JoinKind {
    Invite,
    Knock,
    Space,
    KnockOrSpace,
    Public,
}

impl JoinKind {
    pub(crate) fn first_version(self) -> Option<u32> {
        match self {
            Self::Invite | Self::Public => None,
            Self::Knock => Some(7),
            Self::Space => Some(8),
            Self::KnockOrSpace => Some(10),
        }
    }

    pub(crate) fn uses_spaces(self) -> bool {
        matches!(self, Self::Space | Self::KnockOrSpace)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Support {
    Yes,
    NeedsUpgrade(String),
    No,
}

// A stable room version is a number. Other strings are draft versions, whose rules Breve
// doesn't know.
fn number(version: &str) -> Option<u32> {
    version.parse().ok()
}

/// `available` and `recommended` come from the homeserver's capabilities.
pub(crate) fn support(
    kind: JoinKind,
    version: Option<&str>,
    available: &[String],
    recommended: Option<&str>,
) -> Support {
    let Some(first) = kind.first_version() else {
        return Support::Yes;
    };
    if version.and_then(number).is_some_and(|now| now >= first) {
        return Support::Yes;
    }
    if let Some(recommended) = recommended.filter(|r| number(r).is_some_and(|n| n >= first)) {
        return Support::NeedsUpgrade(recommended.to_owned());
    }
    available
        .iter()
        .filter_map(|v| number(v).filter(|n| *n >= first))
        .min()
        .map_or(Support::No, |n| Support::NeedsUpgrade(n.to_string()))
}

/// Includes spaces the rule lists that the user hasn't joined.
pub(crate) fn space_choices(
    parents: &[String],
    joined: &[String],
    listed: &[String],
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in parents.iter().chain(joined).chain(listed) {
        if !out.contains(id) {
            out.push(id.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{space_choices, support, JoinKind, Support};

    fn versions(list: &[&str]) -> Vec<String> {
        list.iter().map(|v| (*v).to_owned()).collect()
    }

    #[test]
    fn support_follows_rule_and_version() {
        const DRAFT: &str = "org.matrix.msc9999";
        let to = |version: &str| Support::NeedsUpgrade(version.to_owned());
        for (kind, version, known, recommended, expected) in [
            (JoinKind::Invite, Some("1"), &[][..], None, Support::Yes),
            (JoinKind::Public, None, &[], None, Support::Yes),
            (
                JoinKind::Space,
                Some("6"),
                &["6", "9", "10", "11"],
                Some("10"),
                to("10"),
            ),
            // The lowest new enough version replaces a recommended one that is too old.
            (
                JoinKind::KnockOrSpace,
                Some("6"),
                &["6", "9", "10", "11"],
                Some("9"),
                to("10"),
            ),
            (
                JoinKind::Knock,
                Some("5"),
                &["5", "6"],
                Some("6"),
                Support::No,
            ),
            (JoinKind::Knock, Some("5"), &[], None, Support::No),
            (
                JoinKind::Space,
                Some(DRAFT),
                &[DRAFT, "11"],
                Some(DRAFT),
                to("11"),
            ),
            (JoinKind::Knock, None, &[], None, Support::No),
        ] {
            let found = support(kind, version, &versions(known), recommended);
            assert_eq!(found, expected, "{kind:?} {version:?} {known:?}");
        }
    }

    #[test]
    fn each_rule_starts_at_version() {
        let all = versions(&["6", "7", "8", "9", "10", "11", "12"]);
        assert_eq!(
            support(JoinKind::Knock, Some("7"), &all, None),
            Support::Yes
        );
        assert_eq!(
            support(JoinKind::Space, Some("8"), &all, None),
            Support::Yes
        );
        assert_eq!(
            support(JoinKind::KnockOrSpace, Some("10"), &all, None),
            Support::Yes
        );
        assert_eq!(
            support(JoinKind::KnockOrSpace, Some("12"), &all, None),
            Support::Yes
        );
    }

    #[test]
    fn spaces_list_parents_first_once() {
        let got = space_choices(
            &versions(&["!parent:example.org"]),
            &versions(&["!other:example.org", "!parent:example.org"]),
            &versions(&["!gone:example.org", "!other:example.org"]),
        );
        assert_eq!(
            got,
            versions(&[
                "!parent:example.org",
                "!other:example.org",
                "!gone:example.org"
            ])
        );
    }
}
