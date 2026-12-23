use std::cell::Cell;

use gtk::subclass::prelude::*;

use super::ChatView;
use crate::models::RoomObject;
use crate::support::generation::Generation;

/// The derived order matters: a merge only goes up, so a later plain receipt keeps a queued
/// fully-read move.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Queued {
    #[default]
    Nothing,
    Public,
    FullyRead,
}

impl Queued {
    pub(crate) fn merge(self, advance_fully_read: bool) -> Self {
        self.max(if advance_fully_read {
            Self::FullyRead
        } else {
            Self::Public
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    count: u32,
    mentions: u32,
    has_unread: bool,
    has_mention: bool,
}

impl Counts {
    fn of(room: &RoomObject) -> Self {
        Self {
            count: room.unread_count(),
            mentions: room.mention_count(),
            has_unread: room.has_unread(),
            has_mention: room.has_mention(),
        }
    }

    fn put_on(self, room: &RoomObject) {
        room.set_unread_count(self.count);
        room.set_mention_count(self.mentions);
        room.set_has_unread(self.has_unread);
        room.set_has_mention(self.has_mention);
    }

    fn is_clear(self) -> bool {
        Self {
            has_mention: false,
            ..self
        } == Self::default()
    }
}

#[derive(Default)]
pub(crate) struct Rollback {
    stamp: Generation,
    before: Cell<Option<Counts>>,
    noted: Cell<u64>,
}

impl Rollback {
    // Clearing an already clear room keeps the state saved by the earlier clear.
    fn clear(&self, now: Counts) -> u64 {
        let stamp = self.stamp.bump();
        if !now.is_clear() {
            self.before.set(Some(now));
            self.noted.set(stamp);
        }
        stamp
    }

    pub(super) fn reset(&self) {
        self.before.set(None);
        self.noted.set(self.stamp.bump());
    }

    // A failure restores only for the newest receipt and only while the room is still clear. A
    // later sync is more current.
    fn restore_after(&self, stamp: u64, sent: bool, now: Counts) -> Option<Counts> {
        if sent {
            if self.before.get().is_some() && stamp >= self.noted.get() {
                self.before.set(None);
            }
            return None;
        }
        if !self.stamp.is_current(stamp) {
            return None;
        }
        let before = self.before.take();
        if !now.is_clear() {
            return None;
        }
        before
    }
}

impl ChatView {
    /// Sliding sync doesn't always send a `Set` for the user's own read. Threads have their own
    /// receipts and leave room counts alone.
    pub(super) fn clear_unread_optimistic(&self) -> u64 {
        let room = self.imp().room.borrow().clone();
        let Some(room) = room.filter(|_| !self.imp().is_thread.get()) else {
            return self.imp().read.rollback.clear(Counts::default());
        };
        let stamp = self.imp().read.rollback.clear(Counts::of(&room));
        if clear_counts(&room) {
            touch(&room);
        }
        stamp
    }

    pub(super) fn finish_receipt(&self, stamp: u64, sent: bool) {
        let room = self.imp().room.borrow().clone();
        let Some(room) = room.filter(|_| !self.imp().is_thread.get()) else {
            return;
        };
        if let Some(before) = self
            .imp()
            .read
            .rollback
            .restore_after(stamp, sent, Counts::of(&room))
        {
            before.put_on(&room);
            touch(&room);
        }
    }
}

// Returns whether the room was unread. Only then touch it: touching a read room rebinds its row and
// closes its open menu.
fn clear_counts(room: &RoomObject) -> bool {
    let moved = !Counts::of(room).is_clear();
    Counts::default().put_on(room);
    moved
}

fn touch(room: &RoomObject) {
    if let Some(window) = crate::application::instance().and_then(|app| app.roster_window()) {
        window.roster_view().touch_room(room);
    }
}

#[cfg(test)]
mod tests {
    use super::{Counts, Rollback};

    const FIVE: Counts = Counts {
        count: 5,
        mentions: 1,
        has_unread: true,
        has_mention: true,
    };
    const CLEAR: Counts = Counts {
        count: 0,
        mentions: 0,
        has_unread: false,
        has_mention: false,
    };

    #[test]
    fn failed_receipt_restores_counts() {
        let rollback = Rollback::default();
        let stamp = rollback.clear(FIVE);
        assert_eq!(rollback.restore_after(stamp, false, CLEAR), Some(FIVE));
    }

    #[test]
    fn successful_receipt_needs_no_restore() {
        let rollback = Rollback::default();
        let stamp = rollback.clear(FIVE);
        assert_eq!(rollback.restore_after(stamp, true, CLEAR), None);
        let next = rollback.clear(CLEAR);
        assert_eq!(rollback.restore_after(next, false, CLEAR), None);
    }

    #[test]
    fn only_newest_receipt_decides() {
        let rollback = Rollback::default();
        let first = rollback.clear(FIVE);
        let second = rollback.clear(CLEAR);
        assert_eq!(rollback.restore_after(first, false, CLEAR), None);
        assert_eq!(rollback.restore_after(second, false, CLEAR), Some(FIVE));
    }

    #[test]
    fn count_from_sync_stays() {
        let rollback = Rollback::default();
        let stamp = rollback.clear(FIVE);
        let synced = Counts { count: 2, ..CLEAR };
        assert_eq!(rollback.restore_after(stamp, false, synced), None);
    }

    #[test]
    fn older_success_covers_newer_failure() {
        let rollback = Rollback::default();
        let first = rollback.clear(FIVE);
        let second = rollback.clear(CLEAR);
        assert_eq!(rollback.restore_after(first, true, CLEAR), None);
        assert_eq!(rollback.restore_after(second, false, CLEAR), None);
    }

    #[test]
    fn older_receipt_ignored_after_clear() {
        let rollback = Rollback::default();
        let first = rollback.clear(FIVE);
        let synced = Counts { count: 2, ..CLEAR };
        let second = rollback.clear(synced);
        assert_eq!(rollback.restore_after(first, true, CLEAR), None);
        assert_eq!(rollback.restore_after(second, false, CLEAR), Some(synced));
    }

    #[test]
    fn reading_thread_leaves_room_counts() {
        use adw::subclass::prelude::*;

        use crate::models::RoomObject;

        skip_without_gtk!();
        let (view, _asked) = crate::chat::tests::view_with_command();
        let room: RoomObject = glib::Object::new();
        room.set_unread_count(5);
        room.set_has_unread(true);
        view.imp().room.replace(Some(room.clone()));
        view.imp().is_thread.set(true);
        let stamp = view.clear_unread_optimistic();
        assert_eq!(room.unread_count(), 5, "thread read leaves count");
        view.finish_receipt(stamp, false);
        assert_eq!(room.unread_count(), 5);
        assert!(room.has_unread());
    }

    const MENTION_MARK: Counts = Counts {
        has_mention: true,
        ..CLEAR
    };

    #[test]
    fn mention_mark_alone_saves_nothing() {
        let rollback = Rollback::default();
        let first = rollback.clear(FIVE);
        let second = rollback.clear(MENTION_MARK);
        assert_eq!(rollback.restore_after(first, false, CLEAR), None);
        assert_eq!(rollback.restore_after(second, false, CLEAR), Some(FIVE));
        let only = Rollback::default();
        let stamp = only.clear(MENTION_MARK);
        assert_eq!(only.restore_after(stamp, false, CLEAR), None, "no restore");
    }

    #[test]
    fn mention_mark_restores_after_clear() {
        let rollback = Rollback::default();
        let stamp = rollback.clear(FIVE);
        assert_eq!(
            rollback.restore_after(stamp, false, MENTION_MARK),
            Some(FIVE)
        );
    }

    #[test]
    fn clearing_read_room_is_no_op() {
        use crate::models::RoomObject;

        skip_without_gtk!();
        let room: RoomObject = glib::Object::new();
        assert!(!super::clear_counts(&room), "no second clear");
        // The mark follows the newest event, read or not, and it alone moves no row.
        room.set_has_mention(true);
        assert!(!super::clear_counts(&room), "no row move");
        assert!(!room.has_mention());
        room.set_unread_count(5);
        room.set_has_unread(true);
        assert!(super::clear_counts(&room));
        assert_eq!(Counts::of(&room), CLEAR);
    }

    #[test]
    fn reset_forgets_room_before() {
        let rollback = Rollback::default();
        let stale = rollback.clear(FIVE);
        rollback.reset();
        let next = rollback.clear(CLEAR);
        assert_eq!(rollback.restore_after(stale, false, CLEAR), None);
        assert_eq!(rollback.restore_after(next, false, CLEAR), None);
    }

    #[test]
    fn new_timeline_makes_receipt_stale() {
        let read = crate::chat::imp::ReadPosition::default();
        let stale = read.rollback.clear(FIVE);
        read.new_timeline();
        assert_eq!(read.rollback.restore_after(stale, false, CLEAR), None);
    }
}
