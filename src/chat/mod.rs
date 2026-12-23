use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;
use gtk::{gdk, gio};
use matrix_sdk::media::{MediaFormat, MediaRequestParameters};
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk::ruma::OwnedEventId;
use matrix_sdk::Room;

use crate::matrix::{CommandSender, TimelineCommand, TimelineEventItemId};
use crate::models::{
    send_failure_line, send_status_affordance, video_site_label, ItemKind, RoomObject,
    TimelineItemObject, TimelineLog,
};
use crate::settings::{MessageStyle, StoredChoice as _};

mod action_failure;
mod attachments;
mod backfill;
mod command;
mod command_reference;
mod commands;
mod composer;
mod drafts;
mod edit_history;
mod expression;
mod expression_emoji;
mod expression_gif;
#[cfg(feature = "web-embed")]
mod expression_picker;
mod expression_search;
mod expression_shell;
mod expression_sticker;
mod expression_sticker_pack;
mod focus;
mod follow;
mod forget;
pub(crate) mod pack_editor;
use expression_sticker_pack::StickerGrid;
mod helpers;
mod identities;
mod identity_note;
mod image_viewer;
pub(crate) mod invitees;
mod jump;
mod link_preview;
pub(crate) mod start_note;
pub(crate) use link_preview::previews_allowed;
mod earlier_room;
mod invite_note;
mod live;
mod log_keys;
mod media;
mod mention_pill;
mod mentions;
mod on_screen;
mod onboarding;
mod place;
mod poll;
mod poll_votes;
mod pump;
mod quick;
mod receipt;
mod removal;
mod reply;
mod row;
mod scheduled;
pub(crate) use composer::composer_line;
pub(crate) use row::forget_power;
pub(crate) use row::message_link;
#[cfg(feature = "string-pick")]
pub(crate) use row::run_newest_message_action;
#[cfg(test)]
pub(crate) use row::voice_message_sample;
pub(crate) use row::ChatRow;

pub(crate) use voice::keep_unsettled_sends as keep_unsettled_voice_sends;
pub(crate) use voice::kept::prune_at_start as prune_kept_voice;
pub(crate) use voice::recorder::warm as warm_media;
mod location;
mod slash;
#[cfg(test)]
pub(crate) use slash::geo_uri;
mod spellcheck;
mod stickers;
pub(crate) use stickers::clear_pending_removals as clear_sticker_removals;
mod server_notice;
mod successor;
mod timeline;
mod trim;
mod unread_jump;
mod viewer_browse;
mod viewer_details;
mod voice;
#[cfg(test)]
pub(crate) use voice::test_kept;
mod who_reacted;
mod wysiwyg;

pub(crate) use command_reference::present as present_command_reference;
pub(crate) use commands::confirm_profile_change_on;
pub(crate) use drafts::{
    begin_session as begin_drafts, clear as clear_drafts, flush_at_quit as flush_drafts_at_quit,
    has_draft, load as load_drafts,
};

pub(crate) use helpers::quote_source;
use helpers::{
    actions_visible, can_end_poll, completion_query, emoji_hint, extract_code, may_complete,
    quote_lines, receipt_display, receipt_refresh_plan, wrap_code, wrap_selection, CompletionKind,
    ReceiptPlan,
};
pub(crate) use image_viewer::{present_image_viewer, ViewerActions};
use media::{
    apply_media, avatar_look, download_media_to, guess_mime, picker_paintable, preview_slot,
    tile_paintable, write_media_temp, AttachKind,
};
pub(crate) use media::{
    download_media_bytes, fetch_file, open_attachment_elsewhere, open_in_system_app, open_own_file,
    refuses_file, save_attachment, write_media_temp_async,
};
pub(crate) use row::{body_measure, gutter_plan, list_class, show_mention_avatar, GutterPlan};
use slash::{parse_slash, CommandSpec, SlashResult, COMMANDS};
use timeline::{pushed_back, row_factory, typing_pieces, typing_text};
pub(crate) use viewer_browse::{in_viewer, present_room_viewer, Start as ViewerStart};

type OpenThreadHandler = Box<dyn Fn(OwnedEventId)>;

type SearchOpener = std::rc::Rc<dyn Fn(String)>;

type SearchRun = std::rc::Rc<dyn Fn()>;

const PAGINATE_THRESHOLD: f64 = 200.0;
const AUTOFILL_MAX_PAGES: u32 = 8;
const QUICK_REACTIONS: [&str; 6] = ["👍", "❤️", "😂", "🎉", "😮", "😢"];

// Sent as `<font color>`. The display side lifts it for a dark scheme.
const TEXT_COLORS: [&str; 8] = crate::domain::space_color::SENDER_LIGHT;
const TEXT_COLOR_CLASSES: [&str; 8] = [
    "swatch-0", "swatch-1", "swatch-2", "swatch-3", "swatch-4", "swatch-5", "swatch-6", "swatch-7",
];

fn text_color_names() -> [String; 8] {
    [
        gettext("Red"),
        gettext("Orange"),
        gettext("Yellow"),
        gettext("Green"),
        gettext("Teal"),
        gettext("Blue"),
        gettext("Purple"),
        gettext("Pink"),
    ]
}

#[derive(Debug, Clone)]
pub(crate) enum RowAction {
    ToggleReaction(TimelineEventItemId, String),
    Edit(TimelineEventItemId, String),
    /// `false` for another user's event, which only a moderator can redact.
    Redact(TimelineEventItemId, bool),
    OpenThread(String),
    Reply(String),
    RetryDecryption(String),
    RetrySend(TimelineEventItemId),
    DiscardSend(TimelineEventItemId, Option<String>),
    PickExpression(TimelineEventItemId, gtk::Widget),
    ToggleRoomEvents(String),
    /// Poll start event ID, the full new set of answer IDs, and whether the start is stable.
    Vote(String, Vec<String>, bool),
    EndPoll(String, bool),
    Pin(String),
    MarkUnreadFrom(String),
    Report(String),
    Forward(String, bool),
    Quote(String, String),
    JumpToEvent(String),
    MediaLoaded,
    ShowInfo(String),
    EditHistory(String),
    OpenEarlierRoom(matrix_sdk::Room),
}

fn double_click_pause() -> std::time::Duration {
    let millis = gtk::Settings::default().map_or(400, |settings| settings.gtk_double_click_time());
    std::time::Duration::from_millis(u64::try_from(millis).unwrap_or(400))
}

fn typing_word(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .valign(gtk::Align::Center)
        .css_classes(["dimmed", "caption"])
        .build()
}

#[derive(Debug, Clone)]
pub(crate) enum TopCompletion {
    Command(String),
    User(String, String),
    RoomMention,
    Room(String, String),
    Emoji(String),
    Emoticon(String),
    Invitee(String, String),
}

#[derive(Debug, Clone, Default)]
pub(crate) enum PickTarget {
    #[default]
    Send,
    React(TimelineEventItemId),
}

/// Reactions get image tabs only after opt-in, as an image reaction is sent unencrypted.
pub(crate) fn image_tabs_visible(target: &PickTarget, image_reactions: bool) -> bool {
    match target {
        PickTarget::Send => true,
        PickTarget::React(_) => image_reactions,
    }
}

pub(crate) fn custom_reaction_key(text: &str) -> Option<String> {
    let key = text.trim();
    (!key.is_empty()).then(|| key.to_owned())
}

pub(crate) fn picker_search_hint(
    tab: Option<&str>,
    react: bool,
    provider: &crate::gif::provider::Provider,
) -> String {
    match tab {
        // The GIF provider's terms require this exact text, in every language.
        Some("gifs") => provider.search_hint.to_owned(),
        Some("stickers") => gettext("Search stickers"),
        Some("search") => gettext("Search the web"),
        _ if react => gettext("Search emoji, or type text and press Enter"),
        _ => gettext("Search emoji"),
    }
}

pub(crate) fn fills_stickers(tab: Option<&str>) -> bool {
    tab == Some("stickers")
}

/// A popover inside a closing popover never maps or emits `closed`. It keeps the input grab and
/// blocks clicks. So parent outside all popovers.
pub(crate) fn popover_free_anchor(widget: &gtk::Widget) -> gtk::Widget {
    let mut anchor = widget.clone();
    while let Some(parent) = anchor
        .ancestor(gtk::Popover::static_type())
        .and_downcast::<gtk::Popover>()
        .and_then(|popover| popover.parent())
    {
        anchor = parent;
    }
    anchor
}

struct GifTab {
    container: gtk::Stack,
    flow: gtk::FlowBox,
    trending_btn: gtk::ToggleButton,
    recent_btn: gtk::ToggleButton,
    fav_btn: gtk::ToggleButton,
    clear_btn: gtk::Button,
    footer: gtk::Picture,
    no_key: adw::StatusPage,
}

struct PickerParts {
    stack: adw::ViewStack,
    search: gtk::SearchEntry,
    needle: std::rc::Rc<std::cell::RefCell<String>>,
    emoji_filter: gtk::CustomFilter,
    sticker_grid: StickerGrid,
    gif_page: adw::ViewStackPage,
}

struct StickerTab {
    container: gtk::Box,
    grid: StickerGrid,
}

struct SearchTab {
    container: gtk::Box,
    web_mode_btn: gtk::ToggleButton,
    image_mode_btn: gtk::ToggleButton,
    provider_bar: gtk::CenterBox,
    web_provider_buttons: Vec<(&'static str, gtk::ToggleButton)>,
    image_provider_bar: gtk::CenterBox,
    image_provider_buttons: Vec<(&'static str, gtk::ToggleButton)>,
    results_stack: gtk::Stack,
    web_list: gtk::ListBox,
    image_flow: gtk::FlowBox,
    status: gtk::Label,
}

#[derive(Debug)]
enum ComposeOutcome {
    Send(String),
    Edit(TimelineEventItemId, String),
}

pub(crate) fn can_submit(raw: &str) -> bool {
    !raw.trim().is_empty()
}

fn compose_outcome(editing: Option<TimelineEventItemId>, raw: &str) -> Option<ComposeOutcome> {
    if !can_submit(raw) {
        return None;
    }
    let body = raw.trim().to_owned();
    Some(match editing {
        Some(id) => ComposeOutcome::Edit(id, body),
        None => ComposeOutcome::Send(body),
    })
}

#[cfg(test)]
mod tests;

mod imp;

glib::wrapper! {
    pub struct ChatView(ObjectSubclass<imp::ChatView>)
        @extends gtk::Widget, adw::Bin,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for ChatView {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl ChatView {
    fn user_is_viewing(&self) -> bool {
        self.on_screen()
            && self
                .root()
                .and_downcast::<gtk::Window>()
                .is_some_and(|window| window.is_active())
    }

    pub(super) fn receipt_is_public(&self) -> bool {
        let room_id = self
            .imp()
            .room
            .borrow()
            .as_ref()
            .map(RoomObject::room_id)
            .unwrap_or_default();
        crate::settings::public_receipts_in(&room_id)
    }

    // With receipts off or Hidden presence, the receipt is private.
    fn request_receipt(&self, advance_fully_read: bool) {
        if self.receipts_held() {
            return;
        }
        if self.user_is_viewing() {
            let public = self.receipt_is_public();
            let stamp = self.clear_unread_optimistic();
            self.send_command(if advance_fully_read {
                TimelineCommand::MarkRead { public, stamp }
            } else {
                TimelineCommand::SendReadReceipt { public, stamp }
            });
        } else {
            self.imp().read.queue_receipt(advance_fully_read);
        }
    }

    fn flush_pending_receipt(&self) {
        if !self.user_is_viewing() {
            return;
        }
        if let Some(full) = self.imp().read.take_receipt() {
            self.request_receipt(full);
        }
    }

    fn watch_window_active(&self) {
        self.unwatch_window_active();
        let Some(window) = self.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let handler = window.connect_is_active_notify(weak!(self as view, move |window| {
            view.window_activity_changed(window);
        }));
        self.imp()
            .window_active_watch
            .replace(Some((window.downgrade(), handler)));
    }

    fn unwatch_window_active(&self) {
        if let Some((window, handler)) = self.imp().window_active_watch.take() {
            if let Some(window) = window.upgrade() {
                window.disconnect(handler);
            }
        }
    }

    pub(crate) fn open(&self, room: &RoomObject) {
        let Some(sdk_room) = room.room() else {
            return;
        };
        if self.loses_recording_on_open(room, None) {
            let room = room.clone();
            self.after_leaving_recording(move |view| view.open(&room));
            return;
        }
        self.save_place();
        // Runs before the room changes. Otherwise an edit or reply of the old room could overwrite this draft.
        self.leave_compose();
        self.imp().room.replace(Some(room.clone()));
        self.imp().thread_root.replace(None);
        self.note_conversation(&room.room_id());
        self.prime_read_state(room);
        self.imp().is_thread.set(false);
        self.read_room_event_settings(&room.room_id());
        self.imp().composer.save_drafts.set(true);
        let draft = drafts::get(&drafts::key(&room.room_id(), None));
        self.restore_opened_draft(&draft);
        if !draft.is_empty() {
            crate::onboarding::tips::maybe_show(
                crate::onboarding::state::TipId::DraftKept,
                self,
                false,
            );
        }
        self.reset_view(true);
        self.show_start_note(&room.room_id(), &room.display_name());
        self.join_identities(room, &sdk_room);
        self.start_composer_loads(room);
        self.start_timeline(&sdk_room, None);
        self.watch_typing(sdk_room.clone());
        self.watch_banners(&sdk_room);
        self.watch_partner_invite(room);
        self.watch_server_notice(room);
        self.watch_send_errors(sdk_room);
        self.start_reage_timer();
        self.imp().send_later_button.set_visible(false);
        self.refresh_scheduled();
        self.show_first_room_tips(room);
    }

    pub(super) fn prime_read_state(&self, room: &RoomObject) {
        self.imp().trim.walk_on_miss.replace(None);
        self.imp().trim.resume_walk.replace(None);
        let (placed, bottom) = (
            self.imp().read.arm_place(place::recall(&room.room_id())),
            self.imp().focus.force_bottom.replace(false),
        );
        let restore =
            !placed && !bottom && room.has_unread() && crate::settings::RESTORE_READ_POSITION.get();
        self.imp().read.pending_restore.set(restore);
        self.imp().read.defer_fully_read.set(restore);
        self.imp().read.hold_receipts.set(false);
        self.imp().scroll.rewind(!restore && !placed);
        self.arm_unread_jump(room.has_unread() && !restore);
        self.imp().read.new_timeline();
    }

    // History is the costliest part of an open and a restore opens every tab at once, so the
    // timeline waits until the view shows.
    fn start_timeline(&self, sdk_room: &matrix_sdk::Room, thread: Option<OwnedEventId>) {
        if !self.on_screen() {
            self.imp()
                .pending_timeline
                .replace(Some((sdk_room.clone(), thread)));
            return;
        }
        self.imp().pending_timeline.replace(None);
        self.drive_parked_timeline(sdk_room.clone(), thread);
    }

    pub(crate) fn flush_pending_timeline(&self) {
        let parked = self.imp().pending_timeline.take();
        if let Some((sdk_room, thread)) = parked {
            self.drive_parked_timeline(sdk_room, thread);
        }
    }

    fn drive_parked_timeline(&self, sdk_room: matrix_sdk::Room, thread: Option<OwnedEventId>) {
        match thread {
            Some(root) => self.drive_timeline(crate::matrix::open_thread(sdk_room, root)),
            None => self.drive_timeline(crate::matrix::open(sdk_room)),
        }
        if self.imp().read.pending_place.borrow().is_some() {
            self.arm_place_fallback();
        }
        if !self.imp().read.pending_restore.get() {
            return;
        }
        // A reopen starts its own restore, which makes this one stale.
        let weak = self.downgrade();
        let generation = self.imp().timeline_generation.current();
        glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || {
            if let Some(view) = weak.upgrade() {
                if view.imp().timeline_generation.is_current(generation)
                    && view.imp().read.pending_restore.replace(false)
                {
                    view.scroll_to_bottom();
                }
            }
        });
    }

    pub(crate) fn reopen(&self) {
        let Some(room) = self.imp().room.borrow().clone() else {
            return;
        };
        let thread = self.imp().thread_root.borrow().clone();
        match thread {
            Some(event_id) => self.open_thread(&room, event_id),
            None => self.open(&room),
        }
    }

    fn note_conversation(&self, key: &str) {
        if self.imp().repair_key.borrow().as_str() != key {
            self.imp().repair_key.replace(key.to_owned());
            self.imp().cache_repaired.set(false);
        }
    }

    // After a cache repair the running timeline reads a cache nothing writes to. Reopen once per
    // conversation to avoid a loop.
    fn reopen_after_repair(&self) {
        if self.imp().cache_repaired.replace(true) {
            tracing::warn!("event cache repaired again; timeline left as is");
            return;
        }
        tracing::warn!("repaired event cache of conversation; reopening timeline");
        self.reopen();
    }

    fn show_first_room_tips(&self, room: &RoomObject) {
        crate::onboarding::tips::maybe_show(
            crate::onboarding::state::TipId::RoomOpened,
            self,
            false,
        );
        let Some(sdk_room) = room.room() else {
            return;
        };
        let weak = self.downgrade();
        let stamp = self.imp().compose_generation.current();
        glib::spawn_future_local(async move {
            // The state can need a request, and a request needs the tokio reactor.
            let probe = sdk_room.clone();
            let encrypted = crate::support::runtime::spawn_tokio(async move {
                crate::matrix::encryption_of(&probe).await
            })
            .await
            .unwrap_or_default();
            if encrypted != Some(true) || crate::matrix::device_verified(&sdk_room.client()) {
                return;
            }
            if let Some(view) = weak
                .upgrade()
                .filter(|view| view.imp().compose_generation.is_current(stamp))
            {
                crate::onboarding::tips::maybe_show(
                    crate::onboarding::state::TipId::EncryptedRoom,
                    &view,
                    true,
                );
            }
        });
    }

    fn try_restore_read_position(&self) {
        if self.scroll_to_read_marker() {
            self.imp().read.pending_restore.set(false);
        }
    }

    pub(super) fn sync_composer_bar(&self) {
        let imp = self.imp();
        let ended = imp.successor_card.is_revealed()
            || imp.removal_card.is_revealed()
            || imp.server_notice_card.is_revealed();
        imp.composer_bar
            .set_visible(!imp.composer_lent.get() && !ended);
    }

    pub(crate) fn set_composer_visible(&self, visible: bool) {
        let was_pinned = self.imp().scroll.stick_bottom.get();
        self.imp().composer_lent.set(!visible);
        self.sync_composer_bar();
        if was_pinned {
            self.scroll_to_bottom();
        }
    }

    pub(crate) fn is_pinned(&self) -> bool {
        self.imp().scroll.stick_bottom.get()
    }

    /// Callers must read `is_pinned()` before the change, as the resize can clear the pin.
    pub(crate) fn repin_on_idle(&self) {
        self.scroll_to_bottom();
    }

    pub(crate) fn open_thread(&self, room: &RoomObject, root_event_id: OwnedEventId) {
        let Some(sdk_room) = room.room() else {
            return;
        };
        if self.loses_recording_on_open(room, Some(&root_event_id)) {
            let (room, event_id) = (room.clone(), root_event_id);
            self.after_leaving_recording(move |view| view.open_thread(&room, event_id.clone()));
            return;
        }
        self.save_place();
        self.leave_compose();
        self.imp().room.replace(Some(room.clone()));
        self.imp().thread_root.replace(Some(root_event_id.clone()));
        self.imp().send_later_button.set_visible(false);
        if let Some(button) = self.imp().composer.scheduled_button.borrow().as_ref() {
            button.set_visible(false);
        }
        self.note_conversation(&format!("{}/{root_event_id}", room.room_id()));
        self.imp().scroll.rewind(true);
        self.imp().is_thread.set(true);
        self.imp().read.new_timeline();
        self.read_room_event_settings(&room.room_id());
        self.imp().composer.save_drafts.set(true);
        let draft = drafts::get(&drafts::key(&room.room_id(), Some(root_event_id.as_str())));
        if draft.is_empty() {
            drafts::load_thread(&room.room_id(), root_event_id.as_str());
        }
        self.restore_opened_draft(&draft);
        self.reset_view(true);
        self.start_composer_loads(room);
        self.join_identities(room, &sdk_room);
        self.watch_removal(sdk_room.clone());
        self.watch_server_notice(room);
        self.start_timeline(&sdk_room, Some(root_event_id));
        crate::onboarding::tips::maybe_show(
            crate::onboarding::state::TipId::ThreadOpened,
            self,
            false,
        );
    }

    // `keep_recording` keeps a stopped recording when its own room or thread reopens.
    fn reset_view(&self, keep_recording: bool) {
        self.imp().compose_generation.bump();
        self.imp().composer.preview_generation.bump();
        self.imp().composer.complete.leave_room();
        self.drop_send_picker();
        self.keep_edit_as_draft();
        self.cancel_compose();
        if !keep_recording {
            self.discard_recording();
        }
        self.imp().composer.pending_loads.replace(None);
        self.drop_log();
    }

    pub(super) fn drop_log(&self) {
        // Stop each old pump: its indices are for the old store, and an out-of-range insert
        // corrupts the list-item manager.
        let imp = self.imp();
        imp.timeline_generation.bump();
        self.imp().command.replace(None);
        self.imp().opened.set(false);
        self.imp().pending_timeline.replace(None);
        self.imp().trim.parked.set(false);
        self.imp()
            .timeline_list
            .update_state(&[gtk::accessible::State::Busy(false)]);
        self.imp().focus.forget();
        self.end_walk();
        self.imp().bound_window.set(None);
        self.reset_backfill();
        self.imp().load_failed.set(false);
        self.invalidate_content_present();
        if let Some(log) = self.imp().log.get() {
            log.clear();
        }
        self.drop_earlier();
        self.imp().stack.set_visible_child_name("loading");
    }

    pub(crate) fn shutdown(&self) {
        self.keep_held_posts();
        self.save_place();
        self.stop_reage_timer();
        self.cancel_trim();
        self.reset_view(false);
        self.imp().stop_watches();
    }

    fn refresh_show_technical(&self) {
        let room_id = self.imp().room.borrow().as_ref().map(RoomObject::room_id);
        if let Some(room_id) = room_id {
            self.read_room_event_settings(&room_id);
            self.after_log_updated(crate::models::BatchShape::full());
        }
    }

    /// Tests call this directly, as a test process has no `GSettings` schema.
    pub(crate) fn apply_settings_update(&self, updates: crate::settings::ChatUpdates) {
        let (now, later) = crate::settings::split_updates(updates, self.on_screen());
        self.run_updates(now);
        if later.any() {
            let pending = self.imp().pending_updates.get();
            self.imp().pending_updates.set(pending.merged(later));
        }
    }

    pub(crate) fn start_composer_loads(&self, room: &RoomObject) {
        if !self.on_screen() {
            self.imp()
                .composer
                .pending_loads
                .replace(Some(room.clone()));
            return;
        }
        self.imp().composer.pending_loads.replace(None);
        self.run_composer_loads(room);
    }

    pub(crate) fn flush_pending_composer_loads(&self) {
        let parked = self.imp().composer.pending_loads.take();
        if let Some(room) = parked {
            self.run_composer_loads(&room);
        }
    }

    fn run_composer_loads(&self, room: &RoomObject) {
        let Some(sdk_room) = room.room() else {
            return;
        };
        self.load_rooms(sdk_room.client());
        self.load_sticker_packs(sdk_room);
    }

    pub(crate) fn flush_pending_updates(&self) {
        let updates = self.imp().pending_updates.take();
        if updates.any() {
            self.run_updates(updates);
        }
    }

    fn run_updates(&self, updates: crate::settings::ChatUpdates) {
        if updates.filter {
            crate::support::metrics::timed("chat-view filter", || self.refresh_show_technical());
        }
        if updates.rows {
            crate::support::metrics::timed("chat-view rows", || self.apply_message_style());
        }
        if updates.colors {
            let logs = [self.imp().log.get(), self.imp().earlier.log.get()];
            crate::support::metrics::timed("chat-view colors", || {
                logs.into_iter().flatten().for_each(TimelineLog::recolor);
            });
        }
        if updates.spellcheck {
            self.apply_spellcheck_setting();
        }
        if updates.wysiwyg {
            wysiwyg::repaint(&self.imp().message_entry.buffer());
        }
    }

    pub(crate) fn apply_message_style(&self) {
        let imp = self.imp();
        for style in MessageStyle::ALL {
            if let Some(class) = list_class(*style) {
                imp.timeline_list.remove_css_class(class);
            }
        }
        if let Some(class) = list_class(crate::settings::message_style()) {
            imp.timeline_list.add_css_class(class);
        }
        imp.timeline_list.set_factory(Some(&row_factory(self)));
    }

    pub(crate) fn set_avatar_zoom(&self, zoom: f64) {
        let imp = self.imp();
        if (imp.avatar_zoom.get() - zoom).abs() < 0.01 {
            return;
        }
        imp.avatar_zoom.set(zoom);
        imp.timeline_list.set_factory(Some(&row_factory(self)));
    }

    pub(crate) fn set_open_thread_handler(&self, handler: impl Fn(OwnedEventId) + 'static) {
        self.imp().on_open_thread.replace(Some(Box::new(handler)));
    }

    pub(crate) fn retry_all_media(&self) {
        let Some(log) = self.imp().log.get() else {
            return;
        };
        let Some(room) = self.imp().room.borrow().as_ref().and_then(RoomObject::room) else {
            return;
        };
        for item in log.unloaded_media_items() {
            item.retry_media(room.clone());
        }
    }

    pub(crate) fn retry_all_decryption(&self) {
        let Some(log) = self.imp().log.get() else {
            return;
        };
        let sessions = log.utd_session_ids();
        if !sessions.is_empty() {
            self.send_command(TimelineCommand::RetryDecryption(sessions));
        }
    }
}
