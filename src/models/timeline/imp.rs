use std::cell::{Cell, RefCell};

use super::*;
use glib::Properties;

#[derive(Default, Properties)]
#[properties(wrapper_type = super::TimelineItemObject)]
pub struct TimelineItemObject {
    pub item: RefCell<Option<Arc<TimelineItem>>>,
    pub(crate) poll_relation: RefCell<Option<super::PollRelation>>,
    pub(crate) poll_votes: RefCell<Vec<super::PollRelation>>,
    #[property(get, set, builder(ItemKind::Message))]
    pub kind: Cell<ItemKind>,
    #[property(get, set)]
    pub room_event_class: Cell<u8>,
    #[property(get, set)]
    pub location_uri: RefCell<String>,
    #[property(get, set, builder(SendStatus::None))]
    pub send_status: Cell<SendStatus>,
    #[property(get, set, builder(SendFailure::None))]
    pub send_failure: Cell<SendFailure>,
    #[property(get, set)]
    pub send_said: RefCell<String>,
    /// Per mille, or `NO_UPLOAD`.
    #[property(get, set, minimum = -1, maximum = 1000, default = -1)]
    pub upload_permille: Cell<i32>,
    #[property(get, set, builder(Trust::None))]
    pub trust: Cell<Trust>,
    #[property(get, set, builder(AuxSend::None))]
    pub aux_send: Cell<AuxSend>,
    #[property(get, set)]
    pub sender: RefCell<String>,
    #[property(get, set)]
    pub sender_id: RefCell<String>,
    #[property(get, set)]
    pub identity_key: RefCell<String>,
    #[property(get, set)]
    pub account_tag: RefCell<String>,
    /// For a ban, the banned user, who isn't the sender.
    #[property(get, set)]
    pub subject: RefCell<String>,
    #[property(get, set)]
    pub subject_id: RefCell<String>,
    #[property(get, set, nullable)]
    pub avatar: RefCell<Option<gdk::Paintable>>,
    pub avatar_attempts: Cell<u8>,
    /// Timed waits during a deferral send no request, so `avatar_attempts` ignores them.
    pub avatar_defer_rounds: Cell<u8>,
    pub media_attempts: Cell<u8>,
    pub media_source_key: RefCell<Option<String>>,
    pub media_poster_image: RefCell<Option<(String, gdk::Paintable)>>,
    pub media_in_flight: Cell<bool>,
    pub media_fetch_key: RefCell<Option<String>>,
    /// Number of rows showing this item. The far-media sweep skips it while any do.
    pub row_binds: Cell<u8>,
    pub avatar_in_flight: Cell<bool>,
    /// Retries of a deferred image that the network refused.
    pub media_deferrals: Cell<u8>,
    /// All deferred rounds, including those that sent no request. Bounds the total wait.
    pub media_defer_rounds: Cell<u8>,
    #[property(get, set)]
    pub media_failed: Cell<bool>,
    #[property(get, set)]
    pub media_deferred: Cell<bool>,
    #[property(get, set)]
    pub media_hidden: Cell<bool>,
    pub media_revealed: Cell<bool>,
    /// The media `media_revealed` and `media_hidden` apply to. A different one needs Show again.
    pub media_gate_key: RefCell<Option<String>>,
    #[property(get, set)]
    pub utd_session_id: RefCell<String>,
    #[property(get, set)]
    pub utd_help: RefCell<String>,
    #[property(get, set, nullable)]
    pub media_image: RefCell<Option<gdk::Paintable>>,
    #[property(get, set)]
    pub sticker: Cell<bool>,
    #[property(get, set)]
    pub body: RefCell<String>,
    #[property(get, set)]
    pub body_markup: RefCell<String>,
    #[property(get, set)]
    pub body_markup_revealed: RefCell<String>,
    #[property(get, set)]
    pub quote_markup: RefCell<String>,
    #[property(get, set)]
    pub quote_markup_revealed: RefCell<String>,
    #[property(get, set)]
    pub quote_leads: Cell<bool>,
    pub html_source: RefCell<Option<String>>,
    pub attachment_lead: RefCell<Option<String>>,
    pub(crate) body_avatars: RefCell<Vec<crate::models::markup::MentionAvatar>>,
    pub(crate) body_avatars_revealed: RefCell<Vec<crate::models::markup::MentionAvatar>>,
    /// Markup is current for `html_source` and `body`. Populating the row clears it.
    pub markup_computed: Cell<bool>,
    pub body_cut: RefCell<Option<String>>,
    pub body_clamped: Cell<bool>,
    pub show_full: Cell<bool>,
    #[property(get, set)]
    pub timestamp: RefCell<String>,
    /// Unix ms. `0` for a virtual row.
    #[property(get, set)]
    pub timestamp_ms: Cell<u64>,
    #[property(get, set)]
    pub relative_age: RefCell<String>,
    #[property(get, set)]
    pub gap_before: RefCell<String>,
    #[property(get, set)]
    pub is_own: Cell<bool>,
    #[property(get, set)]
    pub grouped: Cell<bool>,
    #[property(get, set)]
    pub fresh: Cell<bool>,
    #[property(get, set)]
    pub edited: Cell<bool>,
    /// Unix ms. `0` if never edited.
    #[property(get, set)]
    pub edited_ms: Cell<u64>,
    #[property(get, set)]
    pub can_edit: Cell<bool>,
    #[property(get, set)]
    pub can_delete: Cell<bool>,
    #[property(get, set)]
    pub event_id: RefCell<String>,
    #[property(get, set)]
    pub reply_count: Cell<u32>,
    #[property(get, set)]
    pub reply_quote: RefCell<String>,
    #[property(get, set)]
    pub reply_to_id: RefCell<String>,
    #[property(get, set)]
    pub state_target: RefCell<String>,
    #[property(get, set)]
    pub state_detail: RefCell<String>,
    pub state_detail_requested: Cell<bool>,
    #[property(get, set)]
    pub thread_preview: RefCell<String>,
    #[property(get, set)]
    pub thread_updated: RefCell<String>,
    /// Rows in the run, set on its leader only. `0` otherwise.
    #[property(get, set)]
    pub tech_group_count: Cell<u32>,
    #[property(get, set)]
    pub tech_group_summary: RefCell<String>,
    #[property(get, set)]
    pub tech_expanded: Cell<bool>,
    #[property(get, set)]
    pub tech_open: Cell<bool>,
    #[property(get, set)]
    pub tech_collapsed: Cell<bool>,
    #[property(get, set)]
    pub earlier: Cell<bool>,
    #[property(get, set)]
    pub upgrade_divider: Cell<bool>,
    #[property(get, set)]
    pub revision: Cell<u32>,
    pub content_hash: Cell<u64>,
    /// Receipts move often, so they bump this and skip `revision`.
    #[property(get, set)]
    pub receipts_revision: Cell<u32>,
    #[property(get, set)]
    pub reactions_revision: Cell<u32>,
    /// The SDK can leave a send in flight forever.
    #[property(get, set)]
    pub send_stalled: Cell<bool>,
    #[property(get, set)]
    pub highlighted: Cell<bool>,
    #[property(get, set)]
    pub reply_target: Cell<bool>,
    #[property(get, set)]
    pub preview_url: RefCell<String>,
    #[property(get, set)]
    pub preview_state: Cell<u8>,
    #[property(get, set)]
    pub preview_title: RefCell<String>,
    #[property(get, set)]
    pub preview_description: RefCell<String>,
    #[property(get, set, nullable)]
    pub preview_image: RefCell<Option<gdk::Paintable>>,
    pub preview_for: RefCell<Option<String>>,
    pub content_json: RefCell<Option<std::sync::Arc<serde_json::Value>>>,
}

#[glib::object_subclass]
impl ObjectSubclass for TimelineItemObject {
    const NAME: &'static str = "TimelineItemObject";
    type Type = super::TimelineItemObject;
}

#[glib::derived_properties]
impl ObjectImpl for TimelineItemObject {
    fn constructed(&self) {
        self.parent_constructed();
        self.upload_permille.set(super::upload::NO_UPLOAD);
        crate::support::metrics::track_timeline_item(1);
    }

    fn dispose(&self) {
        crate::support::metrics::track_timeline_item(-1);
    }
}

impl std::fmt::Debug for TimelineItemObject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TimelineItemObject").finish_non_exhaustive()
    }
}
