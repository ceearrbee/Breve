use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use matrix_sdk::ruma::events::macros::EventContent;
use matrix_sdk::Client;
use serde::{Deserialize, Serialize};

use crate::support::account_data::{self, Synced};

/// A read ignores an ID that no longer exists.
#[derive(Clone, Debug, Default, Serialize, Deserialize, EventContent)]
#[ruma_event(type = "io.github.ceearrbee.space_order", kind = GlobalAccountData)]
pub(crate) struct SpaceOrderEventContent {
    #[serde(default)]
    order: Vec<String>,
    #[serde(default)]
    pinned: Vec<String>,
    #[serde(default)]
    muted: Vec<String>,
}

thread_local! {
    static STORE: RefCell<Synced<SpaceOrderEventContent>> = RefCell::default();
    // The icon strip shows these before the store holds them.
    static PENDING_MUTE: RefCell<HashMap<String, bool>> = RefCell::default();
}

/// `changed` runs on the GTK thread after each new copy.
pub(crate) fn set_client(client: Client, changed: fn()) {
    account_data::attach(&STORE, client, changed);
}

pub(crate) fn clear_client() {
    account_data::detach(&STORE);
    PENDING_MUTE.with(|p| p.borrow_mut().clear());
}

fn read<T>(f: impl FnOnce(&SpaceOrderEventContent) -> T) -> T {
    account_data::read(&STORE, f)
}

fn edit(f: impl FnOnce(&mut SpaceOrderEventContent)) -> bool {
    account_data::edit(&STORE, "the space order was not saved", f)
}

pub(crate) fn order() -> Vec<String> {
    read(|s| s.order.clone())
}

pub(crate) fn pinned() -> HashSet<String> {
    read(|s| s.pinned.iter().cloned().collect())
}

/// For the icon strip order only.
pub(crate) fn muted() -> HashSet<String> {
    let mut muted: HashSet<String> = read(|s| s.muted.iter().cloned().collect());
    PENDING_MUTE.with(|p| {
        for (id, pending) in p.borrow().iter() {
            if *pending {
                muted.insert(id.clone());
            } else {
                muted.remove(id);
            }
        }
    });
    muted
}

pub(crate) fn is_pinned(space_id: &str) -> bool {
    read(|s| s.pinned.iter().any(|id| id == space_id))
}

pub(crate) fn is_muted(space_id: &str) -> bool {
    PENDING_MUTE
        .with(|p| p.borrow().get(space_id).copied())
        .unwrap_or_else(|| read(|s| s.muted.iter().any(|id| id == space_id)))
}

/// False while the arrangement is not loaded.
#[must_use]
pub(crate) fn set_order(order: Vec<String>) -> bool {
    edit(|s| s.order = order)
}

#[must_use]
pub(crate) fn set_pinned(space_id: &str, pinned: bool) -> bool {
    edit(|s| toggle_membership(&mut s.pinned, space_id, pinned))
}

#[must_use]
pub(crate) fn set_muted(space_id: &str, muted: bool) -> bool {
    edit(|s| toggle_membership(&mut s.muted, space_id, muted))
}

/// False if the arrangement is not loaded or any space's change is running. A parent and its
/// sub-space share rooms, and two changes could leave those rooms in either state.
#[must_use]
pub(crate) fn begin_mute(space_id: &str, muted: bool) -> bool {
    if !account_data::writable(&STORE) || mute_running() {
        return false;
    }
    PENDING_MUTE.with(|p| p.borrow_mut().insert(space_id.to_owned(), muted));
    true
}

pub(crate) fn mute_running() -> bool {
    PENDING_MUTE.with(|p| !p.borrow().is_empty())
}

/// False if the store refused.
#[must_use]
pub(crate) fn end_mute(space_id: &str, muted: bool, changed: bool) -> bool {
    PENDING_MUTE.with(|p| p.borrow_mut().remove(space_id));
    !changed || set_muted(space_id, muted)
}

fn toggle_membership(set: &mut Vec<String>, id: &str, member: bool) {
    let position = set.iter().position(|existing| existing == id);
    match (member, position) {
        (true, None) => set.push(id.to_owned()),
        (false, Some(position)) => {
            set.remove(position);
        }
        _ => {}
    }
}

const RANK_PINNED: usize = 0;
const RANK_NORMAL: usize = 1;
const RANK_MUTED: usize = 2;

/// `hierarchy` is the SDK's `(space_id, depth)` list. Only a root moves, with its whole subtree.
pub(crate) fn ordered_spaces(
    hierarchy: &[(String, usize)],
    order: &[String],
    pinned: &HashSet<String>,
    muted: &HashSet<String>,
) -> Vec<(String, usize)> {
    let mut runs = split_roots(hierarchy);
    // A stable sort keeps the hierarchy order of each unlisted root.
    runs.sort_by_key(|run| {
        let id = &run[0].0;
        let rank = rank_of(id, pinned, muted);
        let position = order
            .iter()
            .position(|listed| listed == id)
            .unwrap_or(usize::MAX);
        (rank, position)
    });
    runs.into_iter().flatten().collect()
}

// Entries before the first root form one more run.
fn split_roots(hierarchy: &[(String, usize)]) -> Vec<Vec<(String, usize)>> {
    let mut runs: Vec<Vec<(String, usize)>> = Vec::new();
    for entry in hierarchy {
        if entry.1 == 0 || runs.is_empty() {
            runs.push(vec![entry.clone()]);
        } else {
            let last = runs.len() - 1;
            runs[last].push(entry.clone());
        }
    }
    runs
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Nudge {
    Front,
    Back,
}

fn rank_of(id: &str, pinned: &HashSet<String>, muted: &HashSet<String>) -> usize {
    if pinned.contains(id) {
        RANK_PINNED
    } else if muted.contains(id) {
        RANK_MUTED
    } else {
        RANK_NORMAL
    }
}

// The neighbor must have the same rank, which decides the bucket.
fn nudge_neighbour(
    order: &[String],
    id: &str,
    direction: Nudge,
    pinned: &HashSet<String>,
    muted: &HashSet<String>,
) -> Option<usize> {
    let at = order.iter().position(|listed| listed == id)?;
    let own = rank_of(id, pinned, muted);
    let same_rank = |other: &String| rank_of(other, pinned, muted) == own;
    match direction {
        Nudge::Front => order[..at].iter().rposition(same_rank),
        Nudge::Back => order[at + 1..]
            .iter()
            .position(same_rank)
            .map(|offset| at + 1 + offset),
    }
}

pub(crate) fn can_nudge_space(
    current: &[String],
    id: &str,
    direction: Nudge,
    pinned: &HashSet<String>,
    muted: &HashSet<String>,
) -> bool {
    nudge_neighbour(current, id, direction, pinned, muted).is_some()
}

/// `current` is the order on screen.
pub(crate) fn nudge_space(
    current: &[String],
    id: &str,
    direction: Nudge,
    pinned: &HashSet<String>,
    muted: &HashSet<String>,
) -> Vec<String> {
    let mut order = current.to_vec();
    let Some(neighbour) = nudge_neighbour(&order, id, direction, pinned, muted) else {
        return order;
    };
    let Some(at) = order.iter().position(|listed| listed == id) else {
        return order;
    };
    order.swap(at, neighbour);
    order
}

pub(crate) fn move_space(current: &[String], from: &str, to: &str) -> Vec<String> {
    let mut order = current.to_vec();
    if from == to {
        return order;
    }
    let Some(from_index) = order.iter().position(|id| id == from) else {
        return order;
    };
    let Some(target) = order.iter().position(|id| id == to) else {
        return order;
    };
    // At the target's original index, a drag down drops after it and a drag up before it.
    let moved = order.remove(from_index);
    order.insert(target.min(order.len()), moved);
    order
}

#[cfg(test)]
mod tests {
    use super::{
        can_nudge_space, move_space, nudge_space, ordered_spaces, toggle_membership, Nudge,
    };
    use std::collections::HashSet;

    fn ids(entries: &[(String, usize)]) -> Vec<String> {
        entries.iter().map(|(id, _)| id.clone()).collect()
    }

    fn hierarchy(entries: &[(&str, usize)]) -> Vec<(String, usize)> {
        entries
            .iter()
            .map(|(id, depth)| ((*id).to_owned(), *depth))
            .collect()
    }

    fn set(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn roots_follow_pins_order_mutes() {
        // Each case: roots from the homeserver, stored order, pinned, muted, result.
        type Case = (&'static str, [&'static [&'static str]; 5]);
        let cases: [Case; 8] = [
            (
                "homeserver order",
                [&["a", "b", "c"], &[], &[], &[], &["a", "b", "c"]],
            ),
            (
                "stored order",
                [
                    &["a", "b", "c"],
                    &["c", "a", "b"],
                    &[],
                    &[],
                    &["c", "a", "b"],
                ],
            ),
            (
                "left space",
                [&["a", "b"], &["gone", "b", "a"], &[], &[], &["b", "a"]],
            ),
            (
                "new spaces last",
                [
                    &["new", "a", "b", "newer"],
                    &["b", "a"],
                    &[],
                    &[],
                    &["b", "a", "new", "newer"],
                ],
            ),
            (
                "pinned and muted",
                [
                    &["a", "b", "c", "d"],
                    &[],
                    &["c"],
                    &["a"],
                    &["c", "b", "d", "a"],
                ],
            ),
            (
                "pin beats mute",
                [&["a", "b"], &[], &["a"], &["a"], &["a", "b"]],
            ),
            (
                "order among pins",
                [
                    &["a", "b", "c"],
                    &["c", "b", "a"],
                    &["a", "b"],
                    &[],
                    &["b", "a", "c"],
                ],
            ),
            (
                "unjoined pin",
                [&["a", "b"], &[], &["gone"], &[], &["a", "b"]],
            ),
        ];
        for (name, [roots, order, pinned, muted, shown]) in cases {
            let roots: Vec<_> = roots.iter().map(|id| (*id, 0)).collect();
            let order: Vec<_> = order.iter().map(|id| (*id).to_owned()).collect();
            let out = ordered_spaces(&hierarchy(&roots), &order, &set(pinned), &set(muted));
            assert_eq!(ids(&out), shown, "{name}");
        }
    }

    #[test]
    fn empty_hierarchy_yields_nothing() {
        let out = ordered_spaces(&[], &["a".to_owned()], &set(&["a"]), &set(&[]));
        assert!(out.is_empty());
    }

    #[test]
    fn sub_spaces_travel_with_parent() {
        let h = hierarchy(&[("a", 0), ("a1", 1), ("a2", 2), ("b", 0), ("b1", 1)]);
        let order = ["b".to_owned(), "a".to_owned()];
        let out = ordered_spaces(&h, &order, &set(&[]), &set(&[]));
        assert_eq!(ids(&out), ["b", "b1", "a", "a1", "a2"]);
        // The depths don't change. The icon strip's indentation holds.
        assert_eq!(out[1].1, 1);
        assert_eq!(out[3].1, 1);
        assert_eq!(out[4].1, 2);
    }

    #[test]
    fn hierarchy_below_root_lists_all() {
        let h = hierarchy(&[("orphan", 1), ("a", 0)]);
        let out = ordered_spaces(&h, &[], &set(&[]), &set(&[]));
        assert_eq!(ids(&out), ["orphan", "a"]);
    }

    #[test]
    fn move_space_inserts_at_target() {
        let cases: [(&[&str], &str, &str, &[&str]); 6] = [
            (&["a", "b", "c"], "c", "a", &["c", "a", "b"]),
            (&["a", "b", "c"], "a", "c", &["b", "c", "a"]),
            (&["a", "b"], "a", "a", &["a", "b"]),
            (&["a", "b"], "gone", "a", &["a", "b"]),
            (&["a", "b"], "a", "gone", &["a", "b"]),
            (&[], "a", "b", &[]),
        ];
        for (order, moved, target, out) in cases {
            let order: Vec<_> = order.iter().map(|id| (*id).to_owned()).collect();
            assert_eq!(
                move_space(&order, moved, target),
                out,
                "{moved} to {target}"
            );
        }
    }

    #[test]
    fn nudge_swaps_within_rank() {
        use Nudge::{Back, Front};
        // Each case: order, moved space, direction, pinned, muted, result.
        type Ids = &'static [&'static str];
        let cases: [(Ids, &str, Nudge, Ids, Ids, Ids); 8] = [
            (&["a", "b", "c"], "c", Front, &[], &[], &["a", "c", "b"]),
            (&["a", "b", "c"], "a", Back, &[], &[], &["b", "a", "c"]),
            (&["a", "b"], "a", Front, &[], &[], &["a", "b"]),
            (&["a", "b"], "b", Back, &[], &[], &["a", "b"]),
            (&["a", "b"], "gone", Front, &[], &[], &["a", "b"]),
            (
                &["pin", "a", "mute"],
                "a",
                Front,
                &["pin"],
                &["mute"],
                &["pin", "a", "mute"],
            ),
            (
                &["pin", "a", "mute"],
                "a",
                Back,
                &["pin"],
                &["mute"],
                &["pin", "a", "mute"],
            ),
            (
                &["p1", "p2", "a"],
                "p2",
                Front,
                &["p1", "p2"],
                &[],
                &["p2", "p1", "a"],
            ),
        ];
        for (order, moved, way, pinned, muted, out) in cases {
            let order: Vec<_> = order.iter().map(|id| (*id).to_owned()).collect();
            let nudged = nudge_space(&order, moved, way, &set(pinned), &set(muted));
            assert_eq!(nudged, out, "{moved} {way:?} in {order:?}");
        }
    }

    #[test]
    fn can_nudge_matches_nudge_move() {
        let order = ["a".to_owned(), "b".to_owned()];
        let none = set(&[]);
        assert!(!can_nudge_space(&order, "a", Nudge::Front, &none, &none));
        assert!(can_nudge_space(&order, "a", Nudge::Back, &none, &none));
        assert!(can_nudge_space(&order, "b", Nudge::Front, &none, &none));
        assert!(!can_nudge_space(&order, "b", Nudge::Back, &none, &none));
    }

    #[test]
    fn toggle_membership_no_duplicates() {
        let mut set = vec!["a".to_owned()];
        toggle_membership(&mut set, "a", true);
        assert_eq!(set, ["a"]);
        toggle_membership(&mut set, "b", false);
        assert_eq!(set, ["a"]);
        toggle_membership(&mut set, "a", false);
        assert!(set.is_empty());
    }

    #[test]
    fn mute_shown_now_stored_after() {
        assert!(super::begin_mute("!a:example.org", true));
        assert!(super::is_muted("!a:example.org"));
        assert!(super::muted().contains("!a:example.org"));
        assert!(!super::read(|s| s
            .muted
            .contains(&"!a:example.org".to_owned())));
        assert!(super::end_mute("!a:example.org", true, true));
        assert!(super::read(|s| s
            .muted
            .contains(&"!a:example.org".to_owned())));
        assert!(super::is_muted("!a:example.org"));
    }

    #[test]
    fn mute_pending_start_to_end() {
        assert!(!super::mute_running());
        assert!(super::begin_mute("!p:example.org", true));
        assert!(super::mute_running());
        assert!(
            !super::begin_mute("!p:example.org", false),
            "second change waits"
        );
        assert!(super::is_muted("!p:example.org"));
        assert!(super::end_mute("!p:example.org", true, false));
        assert!(!super::mute_running());
    }

    #[test]
    fn mute_of_other_space_waits() {
        assert!(super::begin_mute("!parent:example.org", true));
        assert!(super::mute_running());
        assert!(!super::begin_mute("!child:example.org", false));
        assert!(super::end_mute("!parent:example.org", true, false));
        assert!(super::begin_mute("!child:example.org", false));
        assert!(super::end_mute("!child:example.org", false, false));
    }

    #[test]
    fn failed_mute_restores_state() {
        assert!(super::begin_mute("!a:example.org", true));
        assert!(super::end_mute("!a:example.org", true, false));
        assert!(!super::is_muted("!a:example.org"));
        assert!(super::muted().is_empty());
        assert!(super::set_muted("!b:example.org", true));
        assert!(super::begin_mute("!b:example.org", false));
        assert!(!super::is_muted("!b:example.org"));
        assert!(super::end_mute("!b:example.org", false, false));
        assert!(super::is_muted("!b:example.org"));
    }

    #[matrix_sdk_test::async_test]
    async fn test_mute_refused_while_store_unloaded() {
        let server = matrix_sdk::test_utils::mocks::MatrixMockServer::new().await;
        crate::support::account_data::hold_unloaded(
            &super::STORE,
            server.client_builder().build().await,
        );
        assert!(!super::begin_mute("!a:example.org", true));
        assert!(!super::is_muted("!a:example.org"));
    }
}
