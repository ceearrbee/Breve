use std::cell::{Cell, RefCell};

use super::super::*;

#[derive(Default)]
pub(crate) struct ReadPosition {
    pub(crate) pending_restore: std::cell::Cell<bool>,
    /// Saved scroll anchor: (event ID, top offset).
    pub(crate) pending_place: RefCell<Option<(String, f64)>>,
    pub(crate) place_round: std::cell::Cell<u32>,
    pub(crate) first_unread: RefCell<Option<String>>,
    pub(crate) first_unread_at: std::cell::Cell<Option<u32>>,
    pub(crate) unread_capture: std::cell::Cell<u8>,
    /// Fully-read marker at open. If no batch shows the divider, the unread start is older than the
    /// loaded page.
    pub(crate) fully_read: RefCell<Option<String>>,
    pub(crate) divider_seen: std::cell::Cell<bool>,
    pub(crate) unread_arm: crate::support::generation::Generation,
    pub(crate) wants_marker: std::cell::Cell<bool>,
    pub(crate) hold_receipts: std::cell::Cell<bool>,
    /// On a restore open the fully-read marker waits for the bottom, to keep the divider.
    pub(crate) defer_fully_read: std::cell::Cell<bool>,
    pub(crate) pending_receipt: std::cell::Cell<super::receipt::Queued>,
    pub(crate) rollback: super::receipt::Rollback,
}

impl ReadPosition {
    pub(crate) fn queue_receipt(&self, advance_fully_read: bool) {
        let queued = self.pending_receipt.get().merge(advance_fully_read);
        self.pending_receipt.set(queued);
    }

    /// `Some(true)` also moves the fully-read marker.
    pub(crate) fn take_receipt(&self) -> Option<bool> {
        match self.pending_receipt.take() {
            super::receipt::Queued::Nothing => None,
            queued => Some(queued == super::receipt::Queued::FullyRead),
        }
    }

    pub(crate) fn receipt_queued(&self) -> bool {
        self.pending_receipt.get() != super::receipt::Queued::Nothing
    }

    pub(crate) fn drop_receipt(&self) {
        self.pending_receipt.take();
    }

    /// A receipt queued for the previous timeline must not mark this one read.
    pub(crate) fn new_timeline(&self) {
        self.drop_receipt();
        self.rollback.reset();
    }

    pub(crate) fn arm_place(&self, place: Option<(String, f64)>) -> bool {
        let found = place.is_some();
        self.place_round.set(self.place_round.get().wrapping_add(1));
        self.pending_place.replace(place);
        found
    }

    pub(crate) fn drop_place(&self, round: u32) -> bool {
        self.place_round.get() == round && self.pending_place.take().is_some()
    }

    pub(crate) fn arm_unread(&self, capture: u8) {
        self.first_unread.replace(None);
        self.fully_read.replace(None);
        self.divider_seen.set(false);
        self.unread_arm.bump();
        self.unread_capture.set(capture);
        self.wants_marker.set(capture > 0);
    }

    pub(crate) fn take_marker_request(&self) -> bool {
        self.wants_marker.replace(false)
    }

    pub(crate) fn spend_capture(&self) -> bool {
        let left = self.unread_capture.get();
        if left == 0 {
            return false;
        }
        self.unread_capture.set(left - 1);
        true
    }

    pub(crate) fn capture_found(&self, event_id: &str) {
        self.first_unread.replace(Some(event_id.to_owned()));
        self.unread_capture.set(0);
        self.divider_seen.set(true);
    }

    pub(crate) fn adopt_older(&self, target: String) {
        self.fully_read.replace(None);
        self.first_unread.replace(Some(target));
        self.first_unread_at.set(None);
    }
}

#[derive(Default)]
pub(crate) struct CompletionData {
    pub(crate) members: RefCell<Vec<(String, String)>>,
    /// Wall-clock ms of the member snapshot, 0 if none.
    pub(crate) members_loaded_at: Cell<i64>,
    pub(crate) members_loading: Cell<bool>,
    pub(crate) can_notify_room: Cell<bool>,
    pub(crate) member_avatars: RefCell<std::collections::HashMap<String, Option<gdk::Paintable>>>,
    pub(crate) stickers: RefCell<Vec<crate::chat::stickers::StickerPack>>,
    pub(crate) emoticons: RefCell<Vec<crate::chat::stickers::Emoticon>>,
    pub(crate) stickers_fetched: std::cell::Cell<Option<(std::time::Instant, u64)>>,
    pub(crate) rooms: RefCell<Vec<(String, String)>>,
    pub(crate) rooms_loaded_at: Cell<i64>,
    pub(crate) rooms_loading: Cell<bool>,
    pub(crate) completions: RefCell<Vec<TopCompletion>>,
    pub(crate) completion_selected: Cell<usize>,
}

impl CompletionData {
    /// Must clear on leave, else a `:shortcode:` could send an image from the previous room before
    /// the next packs arrive.
    pub(crate) fn leave_room(&self) {
        self.members.replace(Vec::new());
        self.members_loaded_at.set(0);
        self.members_loading.set(false);
        self.can_notify_room.set(false);
        self.member_avatars.borrow_mut().clear();
        self.stickers.replace(Vec::new());
        self.emoticons.replace(Vec::new());
        self.stickers_fetched.set(None);
    }
}

#[derive(Default)]
pub(crate) struct FocusState {
    pub(crate) target: RefCell<Option<String>>,
    pub(crate) at_end: Cell<bool>,
    pub(crate) ticket: crate::support::generation::Generation,
    pub(crate) stamp: Cell<u64>,
    pub(crate) pending: RefCell<Option<String>>,
    pub(crate) posts: RefCell<Vec<crate::matrix::TimelineCommand>>,
    pub(crate) posts_room: RefCell<Option<String>>,
    pub(crate) force_bottom: Cell<bool>,
}

impl FocusState {
    pub(crate) fn is_open(&self) -> bool {
        self.target.borrow().is_some()
    }

    /// `None` if `event_id` is already loading.
    pub(crate) fn start(&self, event_id: &str) -> Option<u64> {
        if self.pending.borrow().as_deref() == Some(event_id) {
            return None;
        }
        self.pending.replace(Some(event_id.to_owned()));
        Some(self.ticket.bump())
    }

    pub(crate) fn finish_request(&self, ticket: u64) -> bool {
        let current = self.ticket.is_current(ticket);
        if current {
            self.pending.replace(None);
        }
        current
    }

    pub(crate) fn forget(&self) {
        self.ticket.bump();
        self.pending.replace(None);
        self.target.replace(None);
        self.at_end.set(false);
    }

    pub(crate) fn hold(&self, post: crate::matrix::TimelineCommand, room: Option<String>) -> bool {
        let first = self.posts.borrow().is_empty();
        if first {
            self.posts_room.replace(room);
        }
        self.posts.borrow_mut().push(post);
        first
    }

    pub(crate) fn take_posts(&self) -> (Vec<crate::matrix::TimelineCommand>, Option<String>) {
        (self.posts.take(), self.posts_room.take())
    }
}

#[derive(Default)]
pub(crate) struct ScrollState {
    /// A row lands after `scroll_to_bottom`, so `changed` re-pins until the layout settles.
    pub(crate) stick_bottom: Cell<bool>,
    pub(crate) follow: crate::chat::follow::Follow,
    pub(crate) jump_animation: RefCell<Option<adw::TimedAnimation>>,
    pub(crate) autofill_budget: Cell<u32>,
    pub(crate) event_walk: RefCell<Option<crate::chat::jump::Walk>>,
    pub(crate) walk_serial: crate::support::generation::Generation,
    pub(in crate::chat) return_trip: RefCell<crate::chat::place::return_place::Trip>,
    pub(in crate::chat) landing: RefCell<crate::chat::place::return_place::Landing>,
    pub(crate) pages_back: Cell<u32>,
    pub(crate) auto_scrolling: Cell<bool>,
}

impl ScrollState {
    pub(crate) fn rewind(&self, pinned: bool) {
        self.stick_bottom.set(pinned);
        self.refill_autofill();
        self.pages_back.set(0);
    }

    pub(crate) fn refill_autofill(&self) {
        self.autofill_budget.set(AUTOFILL_MAX_PAGES);
    }

    pub(crate) fn count_page_back(&self) -> Option<u32> {
        if self.stick_bottom.get() {
            return None;
        }
        let pages = self.pages_back.get() + 1;
        self.pages_back.set(pages);
        Some(pages)
    }

    pub(crate) fn spend_autofill(&self, wanted: impl FnOnce() -> bool) -> bool {
        let budget = self.autofill_budget.get();
        if budget == 0 || !wanted() {
            return false;
        }
        self.autofill_budget.set(budget - 1);
        true
    }
}

#[derive(Default)]
pub(crate) struct EarlierState {
    pub(crate) log: std::cell::OnceCell<TimelineLog>,
    pub(crate) room: RefCell<Option<matrix_sdk::Room>>,
    /// Accepts only `Paginate`, so the earlier room gets no send, receipt or read marker.
    pub(crate) command: RefCell<Option<CommandSender>>,
    pub(crate) state: Cell<crate::chat::earlier_room::EarlierRoom>,
}

impl EarlierState {
    pub(crate) fn is_shown(&self) -> bool {
        self.state.get() == crate::chat::earlier_room::EarlierRoom::Shown
    }

    pub(crate) fn reached_start(&self) -> bool {
        !self.is_shown() || self.log.get().is_some_and(TimelineLog::reached_start)
    }

    pub(crate) fn request_page(&self) -> bool {
        if !self.is_shown() {
            return false;
        }
        if let Some(command) = self.command.borrow().as_ref() {
            let _ = command.send(crate::matrix::TimelineCommand::Paginate);
        }
        true
    }

    pub(crate) fn show(&self, room: matrix_sdk::Room, command: CommandSender) {
        if let Some(log) = self.log.get() {
            log.set_room_id(room.room_id().as_str());
        }
        self.room.replace(Some(room));
        self.command.replace(Some(command));
        self.state
            .set(crate::chat::earlier_room::EarlierRoom::Shown);
    }

    pub(crate) fn forget(&self) {
        self.state
            .set(crate::chat::earlier_room::EarlierRoom::Waiting);
        self.command.replace(None);
        self.room.replace(None);
        if let Some(log) = self.log.get() {
            log.clear();
        }
    }
}

#[derive(Default)]
pub(crate) struct NoticeState {
    pub(crate) successor_watch: RefCell<Option<glib::JoinHandle<()>>>,
    pub(crate) removal_watch: RefCell<Option<glib::JoinHandle<()>>>,
    pub(crate) partner_invite_watch: RefCell<Option<glib::JoinHandle<()>>>,
    pub(crate) removed: Cell<bool>,
    pub(crate) server_notice: Cell<bool>,
    pub(crate) server_notice_watch: RefCell<Option<(glib::Object, glib::SignalHandlerId)>>,
    pub(crate) identity_watch: RefCell<Option<glib::JoinHandle<()>>>,
    pub(crate) identity_changes: RefCell<crate::domain::identity_change::ChangeList>,
    pub(crate) identity_shown: RefCell<Option<crate::domain::identity_change::IdentityChange>>,
    pub(crate) identity_changed_at: Cell<Option<std::time::Instant>>,
}

impl NoticeState {
    pub(crate) fn shown_change(
        &self,
        now: std::time::Instant,
    ) -> Option<crate::domain::identity_change::IdentityChange> {
        let first = self.identity_changes.borrow().first().cloned();
        if self.identity_shown.replace(first.clone()) != first {
            self.identity_changed_at.set(Some(now));
        }
        first
    }
}

pub(crate) fn rewatch(slot: &RefCell<Option<glib::JoinHandle<()>>>, handle: glib::JoinHandle<()>) {
    if let Some(previous) = slot.replace(Some(handle)) {
        previous.abort();
    }
}

#[derive(Default)]
pub(crate) struct PickerState {
    pub(crate) gif_generation: crate::support::generation::Generation,
    /// Generation of the last close, so a fill that waited on consent can tell it from a new fill.
    pub(crate) gif_retired: Cell<u64>,
    pub(crate) search_generation: crate::support::generation::Generation,
    pub(crate) sticker_generation: crate::support::generation::Generation,
    pub(crate) pack_refresh: crate::support::generation::Generation,
    pub(crate) target: RefCell<PickTarget>,
    pub(in crate::chat) shell: RefCell<Option<crate::chat::expression_shell::PickerShell>>,
    pub(crate) search_opener: RefCell<Option<SearchOpener>>,
}

impl PickerState {
    pub(crate) fn retire_requests(&self) {
        self.gif_retired.set(self.gif_generation.bump());
        self.search_generation.bump();
        self.sticker_generation.bump();
    }

    pub(crate) fn consent_stamp(&self, asked: u64) -> u64 {
        if self.gif_retired.get() == self.gif_generation.current() {
            self.gif_generation.bump()
        } else {
            asked
        }
    }

    pub(crate) fn target(&self) -> PickTarget {
        self.target.borrow().clone()
    }

    pub(in crate::chat) fn close_shell(&self) {
        // Clone first, as closing runs handlers that can borrow the cell.
        let shell = self.shell.borrow().clone();
        if let Some(shell) = shell {
            shell.close();
        }
    }
}

#[cfg(test)]
mod focus_tests {
    use super::FocusState;
    use crate::matrix::TimelineCommand;

    #[test]
    fn duplicate_message_request_ignored() {
        let focus = FocusState::default();
        let first = focus.start("$a").expect("first request starts");
        assert!(focus.start("$a").is_none());
        let second = focus.start("$b").expect("another message starts");
        assert!(!focus.finish_request(first));
        assert_eq!(focus.pending.borrow().as_deref(), Some("$b"));
        focus.finish_request(second);
        assert!(focus.pending.borrow().is_none());
    }

    #[test]
    fn stale_finish_leaves_newer_request() {
        let focus = FocusState::default();
        let first = focus.start("$a").expect("starts");
        focus.start("$b");
        focus.finish_request(first);
        assert_eq!(focus.pending.borrow().as_deref(), Some("$b"));
    }

    #[test]
    fn forgetting_cancels_answer_and_target() {
        let focus = FocusState::default();
        let ticket = focus.start("$a").expect("starts");
        focus.target.replace(Some("$a".to_owned()));
        focus.at_end.set(true);
        focus.forget();
        assert!(!focus.is_open());
        assert!(!focus.at_end.get());
        assert!(focus.pending.borrow().is_none());
        assert!(!focus.finish_request(ticket));
        assert!(focus.start("$a").is_some());
    }

    #[test]
    fn held_posts_keep_first_room() {
        let focus = FocusState::default();
        assert!(focus.hold(TimelineCommand::Send("a".into()), Some("!one".into())));
        assert!(!focus.hold(TimelineCommand::Send("b".into()), Some("!two".into())));
        let (posts, room) = focus.take_posts();
        assert_eq!(posts.len(), 2);
        assert_eq!(room.as_deref(), Some("!one"));
        assert!(focus.take_posts().0.is_empty());
        assert!(focus.posts_room.borrow().is_none());
    }
}

#[cfg(test)]
mod scroll_tests {
    use super::ScrollState;

    #[test]
    fn rewind_resets_pin_and_budget() {
        let scroll = ScrollState::default();
        scroll.pages_back.set(5);
        scroll.stick_bottom.set(true);
        scroll.rewind(false);
        assert!(!scroll.stick_bottom.get());
        assert_eq!(scroll.pages_back.get(), 0);
        assert_eq!(scroll.autofill_budget.get(), super::AUTOFILL_MAX_PAGES);
        scroll.rewind(true);
        assert!(scroll.stick_bottom.get());
    }

    #[test]
    fn pinned_view_counts_no_page() {
        let scroll = ScrollState::default();
        scroll.stick_bottom.set(true);
        assert_eq!(scroll.count_page_back(), None);
        assert_eq!(scroll.pages_back.get(), 0);
        scroll.stick_bottom.set(false);
        assert_eq!(scroll.count_page_back(), Some(1));
        assert_eq!(scroll.count_page_back(), Some(2));
    }

    #[test]
    fn autofill_spends_budget_when_wanted() {
        let scroll = ScrollState::default();
        scroll.autofill_budget.set(1);
        assert!(!scroll.spend_autofill(|| false));
        assert_eq!(scroll.autofill_budget.get(), 1);
        assert!(scroll.spend_autofill(|| true));
        assert_eq!(scroll.autofill_budget.get(), 0);
        assert!(!scroll.spend_autofill(|| panic!("an empty budget asks nothing")));
        scroll.refill_autofill();
        assert_eq!(scroll.autofill_budget.get(), super::AUTOFILL_MAX_PAGES);
    }
}

#[cfg(test)]
mod read_tests {
    use super::ReadPosition;

    #[test]
    fn queued_receipt_only_goes_up() {
        let read = ReadPosition::default();
        assert!(!read.receipt_queued());
        read.queue_receipt(false);
        read.queue_receipt(true);
        read.queue_receipt(false);
        assert!(read.receipt_queued());
        assert_eq!(read.take_receipt(), Some(true));
        assert_eq!(read.take_receipt(), None);
        read.queue_receipt(false);
        assert_eq!(read.take_receipt(), Some(false));
    }

    #[test]
    fn new_timeline_drops_queued_receipt() {
        let read = ReadPosition::default();
        read.queue_receipt(true);
        read.new_timeline();
        assert_eq!(read.take_receipt(), None);
        read.queue_receipt(true);
        read.drop_receipt();
        assert!(!read.receipt_queued());
    }

    #[test]
    fn later_place_survives_earlier_fallback() {
        let read = ReadPosition::default();
        assert!(read.arm_place(Some(("$a".into(), 4.0))));
        let first = read.place_round.get();
        assert!(!read.arm_place(None));
        assert!(read.arm_place(Some(("$b".into(), 2.0))));
        assert!(!read.drop_place(first));
        assert!(read.pending_place.borrow().is_some());
        assert!(read.drop_place(read.place_round.get()));
        assert!(!read.drop_place(read.place_round.get()));
    }

    #[test]
    fn arming_pill_forgets_last_open() {
        let read = ReadPosition::default();
        read.capture_found("$old");
        read.fully_read.replace(Some("$marker".into()));
        let arm = read.unread_arm.current();
        read.arm_unread(3);
        assert!(read.first_unread.borrow().is_none());
        assert!(read.fully_read.borrow().is_none());
        assert!(!read.divider_seen.get());
        assert!(!read.unread_arm.is_current(arm));
        assert_eq!(read.unread_capture.get(), 3);
    }

    #[test]
    fn unread_marker_requested_once() {
        let read = ReadPosition::default();
        assert!(!read.take_marker_request());
        read.arm_unread(3);
        assert!(read.take_marker_request());
        assert!(!read.take_marker_request());
        read.arm_unread(3);
        read.arm_unread(0);
        assert!(!read.take_marker_request(), "read room");
    }

    #[test]
    fn capture_spends_batches_until_divider() {
        let read = ReadPosition::default();
        assert!(!read.spend_capture());
        read.arm_unread(2);
        assert!(read.spend_capture());
        read.capture_found("$x");
        assert!(!read.spend_capture());
        assert!(read.divider_seen.get());
        assert_eq!(read.first_unread.borrow().as_deref(), Some("$x"));
    }

    #[test]
    fn older_target_resets_cached_index() {
        let read = ReadPosition::default();
        read.fully_read.replace(Some("$m".into()));
        read.first_unread_at.set(Some(9));
        read.adopt_older("$m".into());
        assert!(read.fully_read.borrow().is_none());
        assert_eq!(read.first_unread.borrow().as_deref(), Some("$m"));
        assert_eq!(read.first_unread_at.get(), None);
    }
}

#[cfg(test)]
mod earlier_tests {
    use super::EarlierState;
    use crate::chat::earlier_room::EarlierRoom;
    use crate::matrix::TimelineCommand;

    #[test]
    fn only_shown_room_takes_page() {
        let earlier = EarlierState::default();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        earlier.command.replace(Some(tx));
        for state in [
            EarlierRoom::Waiting,
            EarlierRoom::Asking,
            EarlierRoom::Refused,
        ] {
            earlier.state.set(state);
            assert!(!earlier.request_page());
            assert!(earlier.reached_start());
        }
        assert!(rx.try_recv().is_err());
        earlier.state.set(EarlierRoom::Shown);
        assert!(earlier.request_page());
        assert!(matches!(rx.try_recv(), Ok(TimelineCommand::Paginate)));
        assert!(!earlier.reached_start(), "start not reached");
    }

    #[test]
    fn forgetting_without_sender_waits() {
        let earlier = EarlierState::default();
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        earlier.command.replace(Some(tx));
        earlier.state.set(EarlierRoom::Shown);
        earlier.forget();
        assert_eq!(earlier.state.get(), EarlierRoom::Waiting);
        assert!(earlier.command.borrow().is_none());
        assert!(earlier.room.borrow().is_none());
        assert!(!earlier.request_page());
    }
}

#[cfg(test)]
mod notice_tests {
    use super::NoticeState;
    use crate::domain::identity_change::{ChangeKind, ChangeList};
    use std::time::{Duration, Instant};

    fn one(user: &str) -> ChangeList {
        let mut list = ChangeList::default();
        list.apply([(user.to_owned(), Some(("N".to_owned(), ChangeKind::Changed)))]);
        list
    }

    #[test]
    fn only_new_change_restarts_wait() {
        let notices = NoticeState::default();
        let start = Instant::now();
        assert!(notices.shown_change(start).is_none());
        assert_eq!(notices.identity_changed_at.get(), None);
        notices.identity_changes.replace(one("@alice:example.org"));
        assert!(notices.shown_change(start).is_some());
        let later = start + Duration::from_secs(5);
        notices.identity_changes.replace(one("@alice:example.org"));
        notices.shown_change(later);
        assert_eq!(notices.identity_changed_at.get(), Some(start));
        notices.identity_changes.replace(one("@bob:example.org"));
        notices.shown_change(later);
        assert_eq!(notices.identity_changed_at.get(), Some(later));
        notices.identity_changes.replace(ChangeList::default());
        assert!(notices.shown_change(later).is_none());
    }
}

#[cfg(test)]
mod picker_tests {
    use super::{PickTarget, PickerState};

    #[test]
    fn retire_drops_pending_answers() {
        let picker = PickerState::default();
        let stamps = (
            picker.gif_generation.bump(),
            picker.search_generation.bump(),
            picker.sticker_generation.current(),
        );
        picker.retire_requests();
        assert!(!picker.gif_generation.is_current(stamps.0));
        assert!(!picker.search_generation.is_current(stamps.1));
        assert!(!picker.sticker_generation.is_current(stamps.2));
    }

    #[test]
    fn target_is_last_one_set() {
        let picker = PickerState::default();
        assert!(matches!(picker.target(), PickTarget::Send));
        let id = matrix_sdk::ruma::TransactionId::new();
        picker.target.replace(PickTarget::React(
            matrix_sdk_ui::timeline::TimelineEventItemId::TransactionId(id),
        ));
        assert!(matches!(picker.target(), PickTarget::React(_)));
    }
}
