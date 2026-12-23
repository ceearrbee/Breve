use std::collections::BTreeSet;

use crate::onboarding::state::Surface;

mod run;
pub(crate) use run::{arrive, cancel_request, request, watch_sidebar, Step};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum WalkId {
    Home,
    Conversation,
    RoomSettings,
    Settings,
    Requests,
}

/// Every walk, in menu order. A new walk goes at the end.
pub(crate) const ALL_WALKS: [WalkId; 5] = [
    WalkId::Home,
    WalkId::Conversation,
    WalkId::RoomSettings,
    WalkId::Settings,
    WalkId::Requests,
];

impl WalkId {
    /// The identifier in the `onboarding-walks-seen` set, and the target of `app.show-around`.
    /// Never change a key: the stored set refers to it.
    pub(crate) const fn as_key(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Conversation => "conversation",
            Self::RoomSettings => "room-settings",
            Self::Settings => "settings",
            Self::Requests => "requests",
        }
    }

    pub(crate) fn from_key(key: &str) -> Option<Self> {
        ALL_WALKS.into_iter().find(|id| id.as_key() == key)
    }
}

pub(crate) fn steps_with_copy(
    steps: &[crate::onboarding::eligibility::CoachStep],
    target: impl Fn(crate::onboarding::eligibility::CoachStep) -> Option<gtk::Widget> + Clone + 'static,
) -> Vec<Step> {
    let copy = crate::onboarding::catalog::coach_copy();
    steps
        .iter()
        .filter_map(|&step| {
            let entry = copy.iter().find(|entry| entry.step == step)?;
            let target = target.clone();
            Some(Step {
                target: std::rc::Rc::new(move || target(step)),
                title: entry.title.clone(),
                body: entry.body.clone(),
                position: crate::onboarding::coachmarks::preferred_position(step),
                enter: None,
            })
        })
        .collect()
}

pub(crate) fn should_offer(
    id: WalkId,
    seen: &BTreeSet<String>,
    message_sent: bool,
    running: Option<Surface>,
) -> bool {
    // The conversation walk waits, so a first message is written with no card in the way.
    running.is_none() && !seen.contains(id.as_key()) && (message_sent || id != WalkId::Conversation)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_get_copy_and_target() {
        use crate::onboarding::eligibility::{CONVERSATION_STEPS, HOME_STEPS};
        for walk in [&HOME_STEPS[..], &CONVERSATION_STEPS[..]] {
            let steps = steps_with_copy(walk, |_| None);
            assert_eq!(steps.len(), walk.len());
            assert!(steps
                .iter()
                .all(|step| !step.title.is_empty() && (step.target)().is_none()));
        }
    }

    fn set(keys: &[&str]) -> BTreeSet<String> {
        keys.iter().map(|key| (*key).to_owned()).collect()
    }

    #[test]
    fn walk_keys_round_trip_uniquely() {
        let keys: BTreeSet<&str> = ALL_WALKS.iter().map(|id| id.as_key()).collect();
        assert_eq!(keys.len(), ALL_WALKS.len());
        for id in ALL_WALKS {
            assert_eq!(WalkId::from_key(id.as_key()), Some(id));
        }
        assert_eq!(WalkId::from_key("no-such-part"), None);
        assert_eq!(WalkId::from_key(""), None);
    }

    #[test]
    fn walk_is_offered_once() {
        assert!(should_offer(WalkId::RoomSettings, &set(&[]), false, None));
        assert!(!should_offer(
            WalkId::RoomSettings,
            &set(&["room-settings"]),
            false,
            None
        ));
        assert!(should_offer(
            WalkId::Settings,
            &set(&["room-settings"]),
            false,
            None
        ));
    }

    #[test]
    fn conversation_walk_waits_for_message() {
        let offer = |seen, sent| should_offer(WalkId::Conversation, &seen, sent, None);
        assert!(!offer(set(&[]), false));
        assert!(offer(set(&[]), true));
        assert!(!offer(set(&["conversation"]), true));
    }

    #[test]
    fn walk_waits_for_other_cards() {
        for running in [
            Surface::Setup,
            Surface::CoachMarks,
            Surface::Tips,
            Surface::Tour,
            Surface::Walk,
        ] {
            assert!(!should_offer(WalkId::Home, &set(&[]), true, Some(running)));
        }
    }

    #[test]
    fn mark_keeps_unknown_skips_repeats() {
        let seen = set(&["walk-from-a-later-version"]);
        let next =
            crate::onboarding::state::mark(&seen, WalkId::Requests.as_key()).expect("a change");
        assert!(next.contains("walk-from-a-later-version"));
        assert!(next.contains("requests"));
        assert!(crate::onboarding::state::mark(&next, WalkId::Requests.as_key()).is_none());
    }
}
