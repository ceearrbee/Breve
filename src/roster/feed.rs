use adw::prelude::*;
use adw::subclass::prelude::*;

use super::{is_settled_at_top, RosterView};
use crate::matrix::RoomDiffReceiver;

impl RosterView {
    pub(crate) fn bind(&self, mut receiver: RoomDiffReceiver) {
        self.stop_diffs();
        let task = glib::spawn_future_local(weak!(self as view, async move {
            // Load drafts after the first batch. The load removes drafts of rooms not in the set,
            // which is empty before it.
            let mut drafts_loaded = false;
            while let Some(diffs) = receiver.recv().await {
                let diffs = crate::support::runtime::with_waiting(diffs, &mut receiver);
                if let Some(roster) = view.imp().roster.get() {
                    let since = glib::monotonic_time() - view.imp().last_scroll_us.get();
                    let at_top =
                        is_settled_at_top(view.imp().list_scroller.vadjustment().value(), since);
                    roster.apply(diffs);
                    // A row sorted in above the first row moves the list's anchor down and hides
                    // the new row.
                    let list = view.imp().unified_list.get();
                    if at_top && list.model().is_some_and(|model| model.n_items() > 0) {
                        list.scroll_to(0, gtk::ListScrollFlags::empty(), None);
                    }
                    view.mark_first_paint(&list);
                    let client = view.imp().client.borrow().clone();
                    if let (false, Some(client)) = (drafts_loaded, client) {
                        drafts_loaded = true;
                        crate::chat::load_drafts(client, roster.room_ids());
                    }
                }
                crate::support::runtime::yield_to_main().await;
            }
        }));
        self.imp().diff_task.replace(Some(task));
    }

    fn mark_first_paint(&self, list: &gtk::ListView) {
        use crate::support::metrics::{reached, Mark};
        if reached(Mark::RosterPainted) || list.model().is_none_or(|model| model.n_items() == 0) {
            return;
        }
        crate::support::metrics::reach_after_paint(self, Mark::RosterPainted);
    }

    pub(crate) fn stop_session_tasks(&self) {
        self.stop_diffs();
        self.stop_recovery_watch();
    }

    pub(super) fn stop_diffs(&self) {
        if let Some(task) = self.imp().diff_task.take() {
            task.abort();
        }
    }

    pub(super) fn stop_recovery_watch(&self) {
        if let Some(task) = self.imp().recovery_task.take() {
            task.abort();
        }
    }
}
