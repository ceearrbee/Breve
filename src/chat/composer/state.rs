use std::cell::{Cell, OnceCell, RefCell};

use matrix_sdk::ruma::OwnedEventId;

use crate::chat::imp::CompletionData;
use crate::matrix::TimelineEventItemId;
use crate::models::RoomObject;

#[derive(Default)]
pub(crate) struct ComposerState {
    pub(crate) editing: RefCell<Option<TimelineEventItemId>>,
    pub(crate) pre_edit: RefCell<String>,
    pub(crate) edit_start: RefCell<String>,
    /// Never set while editing.
    pub(crate) replying: RefCell<Option<OwnedEventId>>,
    pub(crate) reply_target: RefCell<Option<glib::WeakRef<crate::models::TimelineItemObject>>>,
    pub(crate) preview_link: RefCell<String>,
    /// Kept until the link changes, so the next key doesn't reopen the closed card.
    pub(crate) preview_dismissed: RefCell<String>,
    pub(crate) preview_generation: crate::support::generation::Generation,
    pub(crate) preview_trigger: OnceCell<Box<dyn Fn()>>,
    pub(crate) avatar_pool: RefCell<Vec<adw::Avatar>>,
    pub(crate) avatars_idle: RefCell<Option<glib::SourceId>>,
    pub(crate) save_drafts: Cell<bool>,
    pub(crate) restoring_draft: Cell<bool>,
    pub(crate) focus_on_show: Cell<bool>,
    pub(crate) complete: CompletionData,
    pub(crate) mention_popover: OnceCell<gtk::Popover>,
    pub(crate) spell_adapter: RefCell<Option<spelling::TextBufferAdapter>>,
    pub(crate) scheduled_button: RefCell<Option<gtk::MenuButton>>,
    /// Member, room and pack loads wait for the map signal.
    pub(crate) pending_loads: RefCell<Option<RoomObject>>,
}

impl ComposerState {
    pub(crate) fn in_context(&self) -> bool {
        self.is_editing() || self.replying.borrow().is_some()
    }

    /// Ending an edit restores the text from before the first edit of a run.
    pub(crate) fn begin_edit(&self, id: TimelineEventItemId, current: &str, body: &str) {
        if self.editing.replace(Some(id)).is_none() {
            self.pre_edit.replace(current.to_owned());
        }
        self.edit_start.replace(body.to_owned());
    }

    pub(crate) fn is_editing(&self) -> bool {
        self.editing.borrow().is_some()
    }

    pub(crate) fn park_under_edit(&self, text: String) -> bool {
        let editing = self.is_editing();
        if editing {
            self.pre_edit.replace(text);
        }
        editing
    }

    pub(crate) fn finish_edit(&self) -> Option<String> {
        self.editing.take()?;
        self.edit_start.take();
        Some(self.pre_edit.take())
    }

    pub(crate) fn leave_edit(&self) {
        self.editing.take();
        self.pre_edit.take();
        self.edit_start.take();
    }

    pub(crate) fn edit_changed(&self, now: &str) -> bool {
        self.is_editing() && self.edit_start.borrow().trim() != now.trim()
    }

    pub(crate) fn draft_after_leaving_edit(&self, now: &str) -> Option<String> {
        if !self.edit_changed(now) || now.trim().is_empty() {
            return None;
        }
        let before = self.pre_edit.borrow();
        let before = before.trim_end();
        let now = now.trim();
        Some(if before.is_empty() {
            now.to_owned()
        } else {
            format!("{before}\n\n{now}")
        })
    }

    /// An edit's text is an old message and must not be saved as a draft.
    pub(crate) fn drafts_active(&self) -> bool {
        self.save_drafts.get() && !self.is_editing()
    }

    pub(crate) fn saves_draft_now(&self) -> bool {
        self.drafts_active() && !self.restoring_draft.get()
    }

    pub(crate) fn field_free(&self, text: &str) -> bool {
        text.trim().is_empty() && !self.in_context()
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::event_id;

    use super::*;

    fn one() -> TimelineEventItemId {
        TimelineEventItemId::EventId(event_id!("$one").to_owned())
    }

    fn two() -> TimelineEventItemId {
        TimelineEventItemId::EventId(event_id!("$two").to_owned())
    }

    #[test]
    fn nested_edit_restores_original_draft() {
        let state = ComposerState::default();
        state.begin_edit(one(), "draft", "first body");
        state.begin_edit(two(), "first body", "second body");
        assert_eq!(*state.edit_start.borrow(), "second body");
        assert_eq!(state.finish_edit().as_deref(), Some("draft"));
        assert!(state.editing.borrow().is_none());
        assert!(state.edit_start.borrow().is_empty());
    }

    #[test]
    fn draft_parks_only_during_edit() {
        let state = ComposerState::default();
        assert!(!state.park_under_edit("saved".to_owned()));
        assert!(state.pre_edit.borrow().is_empty());
        state.begin_edit(one(), "old", "body");
        assert!(state.park_under_edit("saved".to_owned()));
        assert_eq!(state.finish_edit().as_deref(), Some("saved"));
    }

    #[test]
    fn finish_without_edit_returns_nothing() {
        let state = ComposerState::default();
        assert_eq!(state.finish_edit(), None);
    }

    #[test]
    fn edit_changed_only_on_text() {
        let state = ComposerState::default();
        assert!(!state.edit_changed("anything"));
        state.begin_edit(one(), "", "hello");
        assert!(!state.edit_changed("hello\n"));
        assert!(state.edit_changed("hello there"));
        assert!(state.edit_changed(""));
        state.begin_edit(one(), "", " hello");
        assert!(!state.edit_changed("hello"));
    }

    #[test]
    fn leaving_drops_edit_and_text() {
        let state = ComposerState::default();
        state.begin_edit(one(), "draft", "body");
        state.leave_edit();
        assert!(state.pre_edit.borrow().is_empty());
        assert!(state.edit_start.borrow().is_empty());
        assert!(!state.in_context());
        assert_eq!(state.finish_edit(), None);
        assert!(!state.edit_changed("other"));
    }

    #[test]
    fn leaving_edit_merges_draft_and_text() {
        let state = ComposerState::default();
        assert_eq!(state.draft_after_leaving_edit("typed"), None, "no edit");
        state.begin_edit(one(), "half a draft", "the old message");
        assert_eq!(state.draft_after_leaving_edit("the old message"), None);
        assert_eq!(state.draft_after_leaving_edit("  "), None, "nothing typed");
        assert_eq!(
            state
                .draft_after_leaving_edit("the new message\n")
                .as_deref(),
            Some("half a draft\n\nthe new message")
        );
        state.begin_edit(two(), "", "other");
        state.pre_edit.replace(String::new());
        assert_eq!(
            state.draft_after_leaving_edit("changed").as_deref(),
            Some("changed")
        );
    }

    #[test]
    fn reply_or_edit_is_context() {
        let state = ComposerState::default();
        assert!(!state.in_context());
        state.replying.replace(Some(event_id!("$r").to_owned()));
        assert!(state.in_context());
        state.replying.replace(None);
        state.begin_edit(one(), "", "body");
        assert!(state.in_context());
    }

    #[test]
    fn drafts_save_only_outside_edit() {
        let state = ComposerState::default();
        assert!(!state.drafts_active());
        state.save_drafts.set(true);
        assert!(state.drafts_active());
        state.restoring_draft.set(true);
        assert!(state.drafts_active());
        assert!(!state.saves_draft_now());
        state.restoring_draft.set(false);
        assert!(state.saves_draft_now());
        state.begin_edit(one(), "", "body");
        assert!(!state.drafts_active());
        assert!(!state.saves_draft_now());
    }

    #[test]
    fn field_free_empty_no_context() {
        let state = ComposerState::default();
        assert!(state.field_free("  \n"));
        assert!(!state.field_free("words"));
        state.replying.replace(Some(event_id!("$r").to_owned()));
        assert!(!state.field_free(""));
    }
}
