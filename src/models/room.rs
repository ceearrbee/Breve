use gtk::gdk;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use matrix_sdk::notification_settings::RoomNotificationMode;
use matrix_sdk::{Room, RoomState};

use super::avatar;
use super::room_preview::{
    latest_erased, latest_message_memo, preview_lead, preview_line, preview_line_markup,
    LatestMessage,
};

mod imp {
    use std::cell::{Cell, OnceCell, RefCell};

    use super::*;
    use glib::Properties;

    #[derive(Default, Properties)]
    #[properties(wrapper_type = super::RoomObject)]
    pub struct RoomObject {
        pub room: OnceCell<Room>,
        #[property(get, set)]
        pub room_id: RefCell<String>,
        #[property(get, set)]
        pub display_name: RefCell<String>,
        #[property(get, set)]
        pub is_direct: Cell<bool>,
        #[property(get, set)]
        pub partner_status: RefCell<String>,
        #[property(get, set)]
        pub partner_call: RefCell<String>,
        #[property(get, set)]
        pub call_count: Cell<u32>,
        // Minute timer during a call: a member whose device stopped expires without an event.
        pub call_recheck: RefCell<Option<glib::SourceId>>,
        #[property(get, set, builder(crate::domain::trust_text::RoomLock::default()))]
        pub lock: Cell<crate::domain::trust_text::RoomLock>,
        #[property(get, set)]
        pub is_invite: Cell<bool>,
        #[property(get, set)]
        pub is_space: Cell<bool>,
        #[property(get, set)]
        pub direct_user_id: RefCell<String>,
        #[property(get, set)]
        pub parent_space_id: RefCell<String>,
        #[property(get, set)]
        pub parent_space_name: RefCell<String>,
        #[property(get, set)]
        pub is_open: Cell<bool>,
        #[property(get, set)]
        pub is_open_apart: Cell<bool>,
        #[property(get, set)]
        pub is_current: Cell<bool>,
        #[property(get, set)]
        pub unread_count: Cell<u32>,
        #[property(get, set)]
        pub has_unread: Cell<bool>,
        #[property(get, set)]
        pub is_marked_unread: Cell<bool>,
        #[property(get, set)]
        pub has_mention: Cell<bool>,
        #[property(get, set)]
        pub mention_count: Cell<u32>,
        #[property(get, set)]
        pub can_redact_others: Cell<bool>,
        #[property(get, set)]
        pub is_muted: Cell<bool>,
        #[property(get, set)]
        pub is_favourite: Cell<bool>,
        #[property(get, set)]
        pub is_low_priority: Cell<bool>,
        #[property(get, set)]
        pub is_server_notice: Cell<bool>,
        #[property(get, set)]
        pub thread_count: Cell<u32>,
        #[property(get, set)]
        pub last_message: RefCell<String>,
        #[property(get, set)]
        pub last_message_markup: RefCell<String>,
        #[property(get, set)]
        pub last_in_thread: Cell<bool>,
        #[property(get, set)]
        pub last_is_action: Cell<bool>,
        #[property(get, set)]
        pub recency: Cell<u64>,
        #[property(get, set)]
        pub last_ts: Cell<u64>,
        #[property(get, set, nullable)]
        pub avatar: RefCell<Option<gdk::Paintable>>,
        pub avatar_attempts: Cell<u8>,
        pub avatar_defer_rounds: Cell<u8>,
        pub avatar_fetching: Cell<bool>,
        /// `avatar_url` is from the last sync pass. `avatar_url_seen` says whether a pass has run.
        pub avatar_url: RefCell<Option<String>>,
        pub avatar_url_seen: Cell<bool>,
        pub server_name: RefCell<String>,
        pub latest: RefCell<Option<LatestBody>>,
        pub sender_name: RefCell<Option<(matrix_sdk::ruma::OwnedUserId, String)>>,
        pub(super) latest_memo: crate::models::room_preview::Memo,
        pub last_lead: RefCell<String>,
        pub light_running: Cell<bool>,
        pub light_again: Cell<bool>,
        // The task holds the room, and so the client.
        pub info_watch: RefCell<Option<tokio::task::AbortHandle>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for RoomObject {
        const NAME: &'static str = "RoomObject";
        type Type = super::RoomObject;
    }

    /// (sender, plain body, body markup, is action).
    pub(super) type LatestBody = (matrix_sdk::ruma::OwnedUserId, String, Option<String>, bool);

    #[glib::derived_properties]
    impl ObjectImpl for RoomObject {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().connect_last_message_notify(|room| {
                room.set_last_message_markup(
                    glib::markup_escape_text(&room.last_message()).as_str(),
                );
            });
        }

        fn dispose(&self) {
            if let Some(watch) = self.info_watch.take() {
                watch.abort();
            }
            if let Some(recheck) = self.call_recheck.take() {
                recheck.remove();
            }
        }
    }

    impl std::fmt::Debug for RoomObject {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("RoomObject").finish_non_exhaustive()
        }
    }
}

glib::wrapper! {
    pub struct RoomObject(ObjectSubclass<imp::RoomObject>);
}

impl RoomObject {
    pub(crate) fn new(room: &Room) -> Self {
        let obj = Self::from_room(room);
        obj.refresh();
        obj.watch_info();
        obj
    }

    // A test can build the object off the GTK main thread.
    #[expect(clippy::expect_used, reason = "build invariant")]
    fn from_room(room: &Room) -> Self {
        let obj: Self = glib::Object::new();
        obj.imp()
            .room
            .set(room.clone())
            .expect("room is set exactly once");

        obj.set_room_id(room.room_id().as_str());
        let initial_name = crate::matrix::room_label(room);
        // The name needs the direct flag and partner ID that `apply_sync_fields` sets.
        obj.apply_sync_fields(room);
        obj.apply_name(&initial_name);
        obj
    }

    pub(crate) fn room(&self) -> Option<Room> {
        self.imp().room.get().cloned()
    }

    #[cfg(test)]
    pub(crate) fn info_watch(&self) -> Option<tokio::task::AbortHandle> {
        self.imp().info_watch.borrow().clone()
    }

    pub(crate) fn latest_image_source(
        &self,
    ) -> Option<matrix_sdk::ruma::events::room::MediaSource> {
        latest_message_memo(&self.room()?, &self.imp().latest_memo)?.image
    }

    // Writes go through `publish`, which skips unchanged values. A re-sort rebuilds the row.
    fn apply_sync_fields(&self, room: &Room) -> bool {
        let mut moved = publish(&self.is_direct(), room.is_dm(), |v| self.set_is_direct(v));
        moved |= publish(&self.is_invite(), room.state() == RoomState::Invited, |v| {
            self.set_is_invite(v);
        });
        moved |= publish(&self.is_space(), room.is_space(), |v| self.set_is_space(v));
        // An invite can leave the encryption event out, which would read as not encrypted.
        let encrypted = (room.state() == RoomState::Joined)
            .then(|| crate::matrix::known_encryption(&room.encryption_state()))
            .flatten();
        publish(&self.lock(), encrypted.into(), |v| self.set_lock(v));
        self.follow_avatar_url(room);
        let partner = if room.is_dm() {
            crate::matrix::dm_partner(room).map(|id| id.to_string())
        } else {
            None
        };
        moved |= publish(&self.direct_user_id(), partner.unwrap_or_default(), |v| {
            self.set_direct_user_id(v);
        });
        moved |= publish(&self.is_favourite(), room.is_favourite(), |v| {
            self.set_is_favourite(v);
        });
        moved |= publish(&self.is_low_priority(), room.is_low_priority(), |v| {
            self.set_is_low_priority(v);
        });
        let unread = unread_badge_count(
            room.num_unread_messages(),
            room.num_unread_notifications(),
            room.unread_notification_counts().notification_count,
            crate::settings::ROOM_EVENTS_COUNT_AS_UNREAD.get(),
        );
        // `has_mention` reads only the latest event, and the SDK count can read low under sliding
        // sync. The row uses both.
        let mentions = unread_clamp(room.num_unread_mentions());
        let marked = room.is_marked_unread();
        moved |= publish(&self.unread_count(), unread_clamp(unread), |v| {
            self.set_unread_count(v);
        });
        moved |= publish(&self.mention_count(), mentions, |v| {
            self.set_mention_count(v);
        });
        moved |= publish(&self.is_marked_unread(), marked, |v| {
            self.set_is_marked_unread(v);
        });
        moved |= publish(&self.has_unread(), has_unread(unread, marked), |v| {
            self.set_has_unread(v);
        });
        self.read_call(room);
        moved |= publish(
            &self.recency(),
            room.recency_stamp().map_or(0, u64::from),
            |v| self.set_recency(v),
        );
        // Runs before the memo reads the room again, as the memo holds the event of the line.
        if latest_erased(room, &self.imp().latest_memo) && !self.last_message().is_empty() {
            self.set_last_message(String::new());
            self.set_last_message_markup(String::new());
            self.set_last_in_thread(false);
            self.set_last_is_action(false);
            self.imp().last_lead.replace(String::new());
            moved = true;
        }
        let (preview, markup, ts, in_thread, action) = self.take_latest(
            latest_message_memo(room, &self.imp().latest_memo),
            room.own_user_id(),
        );
        let preview_is_empty = preview.is_empty();
        if let Some(preview) = next_preview(&self.last_message(), &preview) {
            self.set_last_message(preview);
            moved = true;
        }
        // Set after the plain line, whose write escapes the markup.
        if !preview_is_empty && self.last_message_markup() != markup {
            self.set_last_message_markup(markup);
        }
        if !preview_is_empty && self.last_in_thread() != in_thread {
            self.set_last_in_thread(in_thread);
        }
        if !preview_is_empty && self.last_is_action() != action {
            self.set_last_is_action(action);
        }
        if next_stamp(self.last_ts(), ts).is_some() {
            self.set_last_ts(ts);
            moved = true;
        }
        moved
    }

    fn take_latest(
        &self,
        parts: Option<LatestMessage>,
        own: &matrix_sdk::ruma::UserId,
    ) -> (String, String, u64, bool, bool) {
        let Some(parts) = parts else {
            self.imp().latest.replace(None);
            return Default::default();
        };
        let (lead, look_up) = preview_lead(&parts.sender, own);
        let lead = if look_up {
            self.known_name(&parts.sender).unwrap_or(lead)
        } else {
            lead
        };
        let action = parts.emote && look_up;
        self.imp()
            .last_lead
            .replace(if action { String::new() } else { lead.clone() });
        let fields = (
            preview_line(&lead, &parts.body, action),
            preview_line_markup(&lead, &parts.body, parts.markup.as_deref(), action),
            parts.ts,
            parts.in_thread,
            action,
        );
        self.imp().latest.replace(look_up.then_some((
            parts.sender,
            parts.body,
            parts.markup,
            parts.emote,
        )));
        fields
    }

    pub(crate) fn refresh(&self) {
        // A request after the session ended would use a dead token.
        if !crate::matrix::session_active() {
            return;
        }
        let Some(room) = self.imp().room.get().cloned() else {
            return;
        };
        self.apply_sync_fields(&room);

        let obj = self.clone();
        let sender = self.latest_sender();
        let avatar_allowed = !self.invite_avatar_hidden();
        glib::spawn_future_local(async move {
            let Ok((name, has_mention, avatar, muted, can_redact_others, sender_name, notices)) =
                crate::support::runtime::spawn_tokio(async move {
                    let notices = crate::matrix::is_server_notice_room(&room).await;
                    let name = room.display_name().await.ok().map(|name| name.to_string());
                    let sender_name = latest_sender_name(&room, sender).await;
                    let has_mention = crate::matrix::latest_event_is_highlight(&room).await;
                    let avatar = if avatar_allowed {
                        avatar::room_avatar(&room).await
                    } else {
                        None
                    };
                    let muted = room.notification_mode().await == Some(RoomNotificationMode::Mute);
                    let own = room.own_user_id();
                    let can_redact_others = room
                        .power_levels()
                        .await
                        .is_ok_and(|levels| levels.user_can_redact_event_of_other(own));
                    (
                        name,
                        has_mention,
                        avatar,
                        muted,
                        can_redact_others,
                        sender_name,
                        notices,
                    )
                })
                .await
            else {
                return;
            };
            obj.apply_resolved(name, sender_name);
            obj.publish_mention(has_mention);
            obj.publish_server_notice(notices);
            obj.set_is_muted(muted);
            obj.set_can_redact_others(can_redact_others);
            let paintable = match avatar {
                Some(bytes) => avatar::decode_avatar(bytes).await,
                None => None,
            };
            let missing = obj.take_fetched_avatar(paintable);
            // A quiet room gets no later `Set`, and a row that stays in view doesn't rebind, so
            // retry here.
            if missing && avatar_allowed {
                glib::timeout_add_seconds_local_once(3, weak!(obj, move || obj.ensure_avatar()));
            }
        });
    }

    fn take_fetched_avatar(&self, paintable: Option<gdk::Paintable>) -> bool {
        if let Some(paintable) = paintable {
            self.set_avatar(Some(paintable));
        }
        self.avatar().is_none()
    }

    fn known_name(&self, sender: &matrix_sdk::ruma::UserId) -> Option<String> {
        self.imp()
            .sender_name
            .borrow()
            .as_ref()
            .filter(|(known, _)| known == sender)
            .map(|(_, name)| name.clone())
    }

    pub(crate) fn last_lead(&self) -> String {
        self.imp().last_lead.borrow().clone()
    }

    fn apply_resolved(
        &self,
        name: Option<String>,
        sender_name: Option<(matrix_sdk::ruma::OwnedUserId, String)>,
    ) {
        if let Some((sender, sender_name)) = sender_name {
            self.apply_sender_name(sender, sender_name);
        }
        if let Some(name) = name.filter(|name| !name.is_empty()) {
            self.apply_name(&name);
        }
    }

    fn apply_sender_name(&self, sender: matrix_sdk::ruma::OwnedUserId, sender_name: String) {
        // A newer message can arrive during the lookup, so skip the old result.
        let resolved = match self.imp().latest.borrow().as_ref() {
            Some((latest, body, markup, emote)) if *latest == sender => Some((
                preview_line(&sender_name, body, *emote),
                preview_line_markup(&sender_name, body, markup.as_deref(), *emote),
                *emote,
            )),
            _ => None,
        };
        let Some((line, markup, action)) = resolved else {
            return;
        };
        self.imp()
            .sender_name
            .replace(Some((sender, sender_name.clone())));
        if let Some(preview) = next_preview(&self.last_message(), &line) {
            self.imp()
                .last_lead
                .replace(if action { String::new() } else { sender_name });
            self.set_last_message(preview);
            self.set_last_message_markup(markup);
        }
    }

    fn apply_name(&self, server_name: &str) {
        let server_name = crate::matrix::room_name_or(server_name, &self.room_id());
        let shown = contact_room_name(self.is_direct(), &self.direct_user_id(), &server_name);
        self.imp().server_name.replace(server_name);
        if shown != self.display_name() {
            self.set_display_name(shown);
        }
    }

    pub(crate) fn reapply_contact_name(&self) {
        let server_name = self.imp().server_name.borrow().clone();
        if !server_name.is_empty() {
            self.apply_name(&server_name);
        }
    }

    pub(crate) fn update_from(&self, room: &Room) -> super::reduce::Updated {
        use super::reduce::Updated;
        match self.imp().room.get() {
            Some(held) if held.room_id() == room.room_id() => {
                if self.refresh_light() {
                    Updated::Changed
                } else {
                    Updated::Unchanged
                }
            }
            _ => Updated::Mismatch,
        }
    }

    fn refresh_light(&self) -> bool {
        if !crate::matrix::session_active() {
            return false;
        }
        let Some(room) = self.imp().room.get().cloned() else {
            return false;
        };
        let moved = self.apply_sync_fields(&room);
        if self.imp().light_running.replace(true) {
            self.imp().light_again.set(true);
        } else {
            self.resolve_light(room);
        }
        moved
    }

    fn resolve_light(&self, room: Room) {
        let obj = self.clone();
        let sender = self.latest_sender();
        glib::spawn_future_local(async move {
            let direct = obj.is_direct();
            let resolved = crate::support::runtime::spawn_tokio(async move {
                let name = room.display_name().await.ok().map(|name| name.to_string());
                let sender_name = latest_sender_name(&room, sender).await;
                let has_mention = crate::matrix::latest_event_is_highlight(&room).await;
                let notices = crate::matrix::is_server_notice_room(&room).await;
                let (status, call) = if direct {
                    (
                        crate::matrix::hero_status(&room).await,
                        crate::matrix::hero_call(&room).await,
                    )
                } else {
                    (None, None)
                };
                (name, has_mention, sender_name, status, call, notices)
            })
            .await;
            // A panic also clears the flag, so the room can refresh again.
            let Ok((name, has_mention, sender_name, status, call, notices)) = resolved else {
                obj.imp().light_running.set(false);
                obj.imp().light_again.set(false);
                return;
            };
            obj.apply_resolved(name, sender_name);
            obj.publish_mention(has_mention);
            obj.publish_server_notice(notices);
            let status = status.unwrap_or_default();
            if obj.partner_status() != status {
                obj.set_partner_status(status);
            }
            // `Some(None)` is a user in a call with no published start time.
            let call = call
                .map(|joined| crate::matrix::call_line(joined, crate::support::time::now_ms()))
                .unwrap_or_default();
            if obj.partner_call() != call {
                obj.set_partner_call(call);
            }
            if obj.avatar().is_none() {
                obj.ensure_avatar();
            }
            obj.imp().light_running.set(false);
            if obj.imp().light_again.take() {
                obj.refresh_light();
            }
        });
    }

    fn latest_sender(&self) -> Option<matrix_sdk::ruma::OwnedUserId> {
        self.imp()
            .latest
            .borrow()
            .as_ref()
            .map(|(sender, ..)| sender.clone())
    }

    fn publish_mention(&self, has_mention: bool) {
        if self.has_mention() != has_mention {
            self.set_has_mention(has_mention);
        }
    }

    // `None` (a failed store read) keeps the flag.
    fn publish_server_notice(&self, notices: Option<bool>) {
        let Some(notices) = notices else { return };
        if self.is_server_notice() != notices {
            self.set_is_server_notice(notices);
        }
    }

    // Heroes and member profiles resolve after the first sync, and a quiet room gets no later `Set`
    // diff.
    fn watch_info(&self) {
        let Some(room) = self.imp().room.get().cloned() else {
            return;
        };
        let (tx, mut rx) = tokio::sync::mpsc::channel::<()>(1);
        let watch = crate::support::runtime::spawn_abortable(async move {
            let mut stream = room.subscribe_info();
            while stream.next().await.is_some() {
                if tx.send(()).await.is_err() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        });
        if let Some(old) = self.imp().info_watch.replace(Some(watch)) {
            old.abort();
        }
        let weak = self.downgrade();
        glib::spawn_future_local(async move {
            while rx.recv().await.is_some() {
                let Some(obj) = weak.upgrade() else {
                    break;
                };
                obj.refresh_light();
            }
        });
    }

    /// Under sliding sync the avatar metadata often arrives after the first `refresh`.
    pub(crate) fn ensure_avatar(&self) {
        const MAX_AVATAR_ATTEMPTS: u8 = 5;
        if self.avatar().is_some() || !crate::matrix::session_active() {
            return;
        }
        if self.imp().avatar_attempts.get() >= MAX_AVATAR_ATTEMPTS {
            return;
        }
        self.fetch_avatar();
    }

    pub(super) fn fetch_avatar(&self) {
        if !crate::matrix::session_active()
            || self.invite_avatar_hidden()
            || self.imp().avatar_fetching.get()
        {
            return;
        }
        let spent = avatar::spend_attempt(&self.imp().avatar_attempts);
        let Some(room) = self.imp().room.get().cloned() else {
            return;
        };
        let obj = self.clone();
        let asked_for = self.imp().avatar_url.borrow().clone();
        self.imp().avatar_fetching.set(true);
        glib::spawn_future_local(async move {
            let outcome = crate::support::runtime::spawn_tokio(async move {
                avatar::room_avatar_outcome(&room).await
            })
            .await
            .unwrap_or(avatar::ImageFetch::Failed);
            obj.imp().avatar_fetching.set(false);
            // The URL changed mid-fetch and `avatar_fetching` blocked that change's fetch.
            // Start it here.
            if *obj.imp().avatar_url.borrow() != asked_for {
                obj.fetch_avatar();
                return;
            }
            // Refund an attempt that sent no request, so one busy origin server doesn't use up
            // every room's budget.
            if spent && !avatar::outcome_spends_attempt(&outcome) {
                let attempts = obj.imp().avatar_attempts.get();
                obj.imp().avatar_attempts.set(attempts.saturating_sub(1));
            }
            if let Some(deferral) = avatar::outcome_deferral(&outcome) {
                avatar::retry_deferred(
                    &obj.imp().avatar_defer_rounds,
                    deferral,
                    weak!(obj, move || obj.fetch_avatar()),
                );
                return;
            }
            if let avatar::ImageFetch::Loaded(bytes) = outcome {
                let paintable = avatar::decode_avatar(bytes).await;
                // A later URL change started its own fetch. This older answer is stale.
                if *obj.imp().avatar_url.borrow() != asked_for {
                    return;
                }
                if let Some(paintable) = paintable {
                    obj.set_avatar(Some(paintable));
                }
            }
        });
    }

    pub(crate) fn reload_avatar(&self) {
        if self.avatar().is_some() {
            return;
        }
        self.imp().avatar_attempts.set(0);
        self.imp().avatar_defer_rounds.set(0);
        self.ensure_avatar();
    }
}

/// `num_unread_messages` excludes membership and state events. The server count covers a fresh
/// device.
pub(crate) fn unread_badge_count(
    messages: u64,
    notifications: u64,
    server_notifications: u64,
    room_events_count: bool,
) -> u64 {
    if room_events_count {
        return server_notifications.max(notifications).max(messages);
    }
    messages
}

fn unread_clamp(count: u64) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn has_unread(unread_count: u64, marked: bool) -> bool {
    unread_count > 0 || marked
}

// Each `GObject` notify re-sorts or re-filters the row.
fn publish<T: PartialEq>(current: &T, incoming: T, set: impl FnOnce(T)) -> bool {
    if *current == incoming {
        return false;
    }
    set(incoming);
    true
}

// Empty `incoming` means "not ready yet", and publishing it would hide the line or change the row
// height. `None` keeps the current preview.
fn next_preview(current: &str, incoming: &str) -> Option<String> {
    if incoming.is_empty() || incoming == current {
        return None;
    }
    Some(incoming.to_owned())
}

// Zero `incoming` means "no time yet" and would move the row to the bottom. A lower stamp is real:
// a redaction steps the latest message back.
fn next_stamp(current: u64, incoming: u64) -> Option<u64> {
    if incoming == 0 || incoming == current {
        return None;
    }
    Some(incoming)
}

async fn latest_sender_name(
    room: &Room,
    sender: Option<matrix_sdk::ruma::OwnedUserId>,
) -> Option<(matrix_sdk::ruma::OwnedUserId, String)> {
    let sender = sender?;
    let member = room.get_member_no_sync(&sender).await.ok()??;
    let name = crate::matrix::shown_name(member.display_name())?;
    Some((sender, name))
}

fn contact_room_name(is_direct: bool, partner_id: &str, server_name: &str) -> String {
    if is_direct && !partner_id.is_empty() {
        crate::contacts::display_name(partner_id, server_name)
    } else {
        server_name.to_owned()
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod sdk_tests;
