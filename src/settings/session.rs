//! The open-conversation record holds room IDs and thread roots, never message content.

use super::keys::{OPEN_LAYOUT, OPEN_ROOMS, OPEN_ROOM_CURRENT};
use super::SETTINGS;

/// Each reopened conversation builds a timeline and subscribes its room to sync, so the record is
/// bounded.
pub(crate) const REOPEN_CAP: usize = 12;

pub(crate) fn current_open_room() -> Option<String> {
    Some(OPEN_ROOM_CURRENT.get()).filter(|id| !id.is_empty())
}

pub(crate) fn open_layout() -> Option<String> {
    Some(OPEN_LAYOUT.get()).filter(|text| !text.is_empty())
}

/// Only changed keys are written, as each write hits the disk and, with the keyfile backend, syncs.
pub(crate) fn set_open_rooms(rooms: &[String], current: Option<&str>, layout: Option<&str>) {
    let (current, layout) = (current.unwrap_or_default(), layout.unwrap_or_default());
    let rooms_changed = OPEN_ROOMS.get() != rooms;
    let current_changed = OPEN_ROOM_CURRENT.get() != current;
    let layout_changed = OPEN_LAYOUT.get() != layout;
    SETTINGS.with(|s| {
        if rooms_changed {
            s.set_strv(OPEN_ROOMS.name, rooms);
        }
        if current_changed {
            s.set_string(OPEN_ROOM_CURRENT.name, current);
        }
        if layout_changed {
            s.set_string(OPEN_LAYOUT.name, layout);
        }
    });
}

#[cfg(test)]
pub(crate) fn to_persist(open: &[String], mru: &[&str], cap: usize) -> Vec<String> {
    to_persist_by(open, mru, cap, str::to_owned)
}

pub(crate) fn to_persist_by(
    open: &[String],
    mru: &[&str],
    cap: usize,
    room_of: impl Fn(&str) -> String,
) -> Vec<String> {
    let rank = |id: &String| {
        let room = room_of(id);
        mru.iter()
            .position(|seen| *seen == room)
            .unwrap_or(usize::MAX)
    };
    let mut ordered: Vec<String> = Vec::with_capacity(open.len());
    for id in open {
        if !ordered.contains(id) {
            ordered.push(id.clone());
        }
    }
    ordered.sort_by_cached_key(rank);
    ordered.truncate(cap);
    ordered
}

#[cfg(test)]
mod tests {
    use super::to_persist;

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| (*v).to_owned()).collect()
    }

    #[test]
    fn record_follows_recency_list() {
        let open = ids(&["!a", "!b", "!c"]);
        assert_eq!(
            to_persist(&open, &["!c", "!a", "!b"], 10),
            ids(&["!c", "!a", "!b"])
        );
    }

    #[test]
    fn cap_drops_oldest_visits() {
        let open = ids(&["!a", "!b", "!c", "!d"]);
        assert_eq!(
            to_persist(&open, &["!d", "!c", "!b", "!a"], 2),
            ids(&["!d", "!c"])
        );
    }

    #[test]
    fn unfocused_room_survives() {
        let open = ids(&["!never", "!seen"]);
        assert_eq!(to_persist(&open, &["!seen"], 10), ids(&["!seen", "!never"]));
    }

    #[test]
    fn room_open_twice_one_entry() {
        let open = ids(&["!a", "!b", "!a"]);
        assert_eq!(to_persist(&open, &["!a", "!b"], 10), ids(&["!a", "!b"]));
    }

    #[test]
    fn no_open_room_writes_nothing() {
        assert!(to_persist(&[], &["!a"], 10).is_empty());
    }
}
