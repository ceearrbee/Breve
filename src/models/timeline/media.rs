use super::*;

mod candidates;

pub(crate) use candidates::set_image_box_source;
#[cfg(test)]
pub(crate) use candidates::DEFAULT_IMAGE_BOX;
use candidates::{display_scale, image_box, media_candidates, Thumbnail};

const MAX_MEDIA_ATTEMPTS: u8 = 3;

struct FetchMiss {
    undecodable: bool,
    deferred: Option<avatar::Deferral>,
}

fn media_settled(
    failed: bool,
    deferred: bool,
    fetched: Option<&str>,
    current: Option<&str>,
) -> bool {
    (failed || deferred) && fetched == current
}

fn failed_retry_wait(attempts: u8, cooldown: Option<std::time::Duration>) -> std::time::Duration {
    let backoff = std::time::Duration::from_secs(2u64.saturating_pow(u32::from(attempts).min(6)));
    cooldown.map_or(backoff, |rest| rest.max(backoff))
}

fn refunded(attempts: u8, spent: bool) -> u8 {
    attempts.saturating_sub(u8::from(spent))
}

impl super::TimelineItemObject {
    pub(crate) fn fetch_media(&self, room: Room) {
        if media_settled(
            self.media_failed(),
            self.media_deferred(),
            self.imp().media_fetch_key.borrow().as_deref(),
            self.current_media_key().as_deref(),
        ) {
            return;
        }
        self.start_media_fetch(room);
    }

    fn start_media_fetch(&self, room: Room) {
        if !avatar::should_fetch_media(
            self.media_image().is_some(),
            self.imp().media_attempts.get(),
            MAX_MEDIA_ATTEMPTS,
        ) {
            return;
        }
        // A local echo tries the send-queue cache but spends no budget. The remote event that
        // replaces it runs this again.
        let event_id = self.event_id();
        let sending = event_id.is_empty();
        let requests = self.image_requests();
        if requests.is_empty() || !self.media_shown(&room) {
            // A deferral's timer that ends here must not leave the row settled.
            if self.media_deferred() {
                self.set_media_deferred(false);
            }
            return;
        }
        if self.imp().media_in_flight.replace(true) {
            return;
        }
        let spent = !avatar::media_in_cooldown() && !sending;
        if spent {
            self.imp()
                .media_attempts
                .set(self.imp().media_attempts.get() + 1);
        }
        let source_key = self.current_media_key();
        self.imp().media_fetch_key.replace(source_key.clone());
        let obj = self.clone();
        glib::spawn_future_local(async move {
            tracing::debug!(
                event = crate::logging::scoped(&event_id),
                "inline image: fetching"
            );
            let client = room.client();
            let Some(miss) = obj
                .fetch_candidates(client, requests, source_key, &event_id)
                .await
            else {
                return;
            };
            obj.finish_fetch(room, &event_id, &miss, spent, sending);
        });
    }

    async fn fetch_candidates(
        &self,
        client: matrix_sdk::Client,
        requests: Vec<MediaRequestParameters>,
        source_key: Option<String>,
        event_id: &str,
    ) -> Option<FetchMiss> {
        let mut queue: std::collections::VecDeque<_> = requests.into();
        let mut deferred: Option<avatar::Deferral> = None;
        let mut undecodable = false;
        while let Some(request) = queue.pop_front() {
            let fetch = (client.clone(), request.clone());
            let outcome = crate::support::runtime::spawn_tokio(async move {
                avatar::fetch_image_outcome(&fetch.0, &fetch.1).await
            })
            .await
            .unwrap_or(avatar::ImageFetch::Failed);
            if self.current_media_key() != source_key {
                return None;
            }
            match outcome {
                avatar::ImageFetch::Loaded(loaded) => {
                    let fetch = (client.clone(), request.clone());
                    if self
                        .apply_fetched_media(loaded, source_key.clone(), event_id, fetch)
                        .await
                    {
                        return None;
                    }
                    if self.current_media_key() != source_key {
                        return None;
                    }
                    undecodable = true;
                    if let Some(file) = avatar::full_file_fallback(&request) {
                        queue.push_back(file);
                    }
                }
                avatar::ImageFetch::Deferred(next) => {
                    deferred = Some(deferred.map_or(next, |prev| prev.soonest(next)));
                }
                avatar::ImageFetch::Failed => {}
            }
        }
        (self.current_media_key() == source_key).then_some(FetchMiss {
            undecodable,
            deferred,
        })
    }

    fn finish_fetch(
        &self,
        room: Room,
        event_id: &str,
        miss: &FetchMiss,
        spent: bool,
        sending: bool,
    ) {
        // Clear the guard only after the outcome. A revision could otherwise start a second decode.
        self.imp().media_in_flight.set(false);
        let end = super::fetch_end::fetch_end(miss.undecodable, miss.deferred.is_some());
        match (end, miss.deferred) {
            // Refund the attempt and retry once the deferral ends, as a settled timeline
            // doesn't rebind.
            (super::fetch_end::FetchEnd::Retry, Some(deferral)) => {
                let attempts = self.imp().media_attempts.get();
                self.imp().media_attempts.set(refunded(attempts, spent));
                self.retry_deferred_media(room, deferral);
            }
            (super::fetch_end::FetchEnd::Undecodable, _) => {
                self.set_media_deferred(false);
                self.set_media_failed(true);
            }
            _ if sending => tracing::debug!("inline image: not cached yet while sending"),
            _ => self.after_failed_fetch(room, event_id),
        }
    }

    fn after_failed_fetch(&self, room: Room, event_id: &str) {
        tracing::warn!(
            event = crate::logging::scoped(event_id),
            "inline image: fetch failed"
        );
        self.set_media_deferred(false);
        if avatar::should_fetch_media(false, self.imp().media_attempts.get(), MAX_MEDIA_ATTEMPTS) {
            self.retry_failed_media(room);
        } else {
            self.set_media_failed(true);
        }
    }

    fn retry_failed_media(&self, room: Room) {
        let wait = failed_retry_wait(
            self.imp().media_attempts.get(),
            crate::matrix::media_limiter::cooldown_remaining(),
        );
        let weak = self.downgrade();
        glib::timeout_add_local_once(wait, move || {
            if let Some(obj) = weak.upgrade() {
                if obj.media_image().is_none() && !obj.media_failed() {
                    obj.fetch_media(room);
                }
            }
        });
    }

    pub(super) async fn apply_fetched_media(
        &self,
        bytes: Vec<u8>,
        source_key: Option<String>,
        event_id: &str,
        fetch: (matrix_sdk::Client, MediaRequestParameters),
    ) -> bool {
        // The next `Set` drops a picture whose source the item no longer has.
        if self.current_media_key() != source_key {
            return false;
        }
        let len = bytes.len();
        let animated = if self.is_animated_image() {
            let autoplay = crate::domain::avatar_motion::timeline_plays(
                crate::settings::ANIMATION_AUTOPLAY.get(),
                crate::models::motion_allowed(),
            );
            let paintable =
                crate::models::animated_paintable_from_bytes(glib::Bytes::from(&bytes), autoplay)
                    .await;
            if let Some(animated) = paintable
                .as_ref()
                .and_then(|p| p.downcast_ref::<crate::models::AnimatedPaintable>())
            {
                animated.set_refetch(move || refetch(fetch.clone()));
            }
            paintable
        } else {
            None
        };
        let paintable = match animated {
            Some(paintable) => Some(paintable),
            None => avatar::decode_paintable(bytes).await,
        };
        // The source changed mid-decode, so the in-flight mark now belongs to the new fetch.
        if self.current_media_key() != source_key {
            return false;
        }
        if let Some(paintable) = paintable {
            self.set_media_failed(false);
            self.set_media_deferred(false);
            self.imp().media_source_key.replace(source_key);
            self.set_media_image(Some(paintable));
            tracing::debug!(
                event = crate::logging::scoped(event_id),
                bytes = len,
                "inline image: set"
            );
        } else {
            tracing::warn!(
                event = crate::logging::scoped(event_id),
                bytes = len,
                mimetype = self.declared_mimetype().unwrap_or_default(),
                "inline image: decode failed"
            );
            return false;
        }
        self.imp().media_in_flight.set(false);
        true
    }

    // Only a refused request counts toward `MAX_REFUSALS` and raises the backoff.
    fn retry_deferred_media(&self, room: Room, deferral: avatar::Deferral) {
        const MAX_REFUSALS: u8 = 4;
        const MAX_ROUNDS: u8 = 16;

        let imp = self.imp();
        let event_id = self.event_id();
        let rounds = imp.media_defer_rounds.get().saturating_add(1);
        imp.media_defer_rounds.set(rounds);
        let refusals = if deferral.asked {
            let refusals = imp.media_deferrals.get().saturating_add(1);
            imp.media_deferrals.set(refusals);
            refusals
        } else {
            imp.media_deferrals.get()
        };
        if refusals >= MAX_REFUSALS || rounds >= MAX_ROUNDS {
            tracing::warn!(
                event = crate::logging::scoped(&event_id),
                refusals,
                rounds,
                "inline image: still deferred, offering retry"
            );
            self.set_media_deferred(false);
            self.set_media_failed(true);
            return;
        }
        self.set_media_deferred(true);
        let wait = deferral.retry_after + avatar::defer_backoff(refusals);
        tracing::debug!(
            event = crate::logging::scoped(&event_id), refusals, rounds, asked = deferral.asked, wait = ?wait,
            "inline image: deferred, retrying later"
        );
        glib::timeout_add_local_once(
            wait,
            weak!(self as obj, move || obj.start_media_fetch(room)),
        );
    }

    pub(crate) fn media_shown(&self, room: &Room) -> bool {
        let Some(shown) = self.media_verdict(room) else {
            return false;
        };
        if self.media_hidden() == shown {
            self.set_media_hidden(!shown);
        }
        shown
    }

    pub(crate) fn poster_shown(&self, room: &Room) -> bool {
        self.media_verdict(room).unwrap_or(false)
    }

    pub(crate) fn media_gate(&self, room: &Room) -> crate::domain::media_preview::Gate {
        crate::domain::media_preview::Gate::of(self.media_verdict(room))
    }

    pub(crate) fn link_video(&self) -> Option<String> {
        (crate::settings::URL_PREVIEW_ENABLED.get()
            && !crate::support::parent_lock::blocks(crate::domain::parental::Limit::LinkPreviews))
        .then(|| self.message_video_url())
        .flatten()
        .filter(|url| crate::support::net::secure(url).is_ok())
    }

    pub(crate) fn is_gated_video(&self) -> bool {
        self.video_card().is_some() || self.link_video().is_some()
    }

    pub(crate) fn gate_video(&self, room: &Room) {
        // A setting (link previews) can remove the video without new content.
        self.follow_gated_media();
        if self.is_gated_video() {
            self.media_shown(room);
        }
    }

    /// A video-site link has no button and opens in the browser until the settings show the media.
    pub(crate) fn video_may_play(&self, room: Option<&Room>) -> bool {
        let gate = room.map_or(crate::domain::media_preview::Gate::Waiting, |room| {
            self.media_gate(room)
        });
        let hideable = self.is_gated_video() || self.message_video_site_url().is_some();
        crate::domain::media_preview::video_may_play(hideable, gate)
    }

    pub(crate) fn video_waits(&self, room: Option<&Room>) -> bool {
        let gate = room.map_or(crate::domain::media_preview::Gate::Waiting, |room| {
            self.media_gate(room)
        });
        crate::domain::media_preview::video_waits(self.is_gated_video(), gate)
    }

    fn media_verdict(&self, room: &Room) -> Option<bool> {
        if (self.imp().media_revealed.get() && !crate::matrix::media_preview::parent_hides(room))
            || self
                .gated_media_key()
                .is_some_and(|key| crate::matrix::media_preview::revealed(room.room_id(), &key))
        {
            return Some(true);
        }
        crate::matrix::media_preview::media_allowed(room, self.is_own())
    }

    pub(crate) fn parent_hides_media(&self, room: &Room) -> bool {
        crate::matrix::media_preview::parent_hides(room)
            && match self.gated_media_key() {
                Some(_) => self.media_verdict(room) != Some(true),
                None => self.room_file().is_some_and(|file| {
                    crate::matrix::media_preview::parent_hides_file(room, &file)
                }),
            }
    }

    pub(crate) fn reveal_media(&self, room: Room) {
        self.imp().media_revealed.set(true);
        if let Some(key) = self.gated_media_key() {
            crate::matrix::media_preview::reveal(room.room_id(), &key);
        }
        self.gate_video(&room);
        self.retry_media(room);
    }

    fn gated_media_key(&self) -> Option<String> {
        use matrix_sdk::media::UniqueKey;
        self.current_media_key()
            .or_else(|| self.video_source().map(|source| source.unique_key()))
            .or_else(|| self.link_video())
    }

    fn video_source(&self) -> Option<MediaSource> {
        let item = self.imp().item.borrow();
        let message = item.as_ref()?.as_event()?.content().as_message()?;
        match message.msgtype() {
            MessageType::Video(video) => Some(video.source.clone()),
            _ => None,
        }
    }

    pub(super) fn follow_gated_media(&self) {
        let key = self.gated_media_key();
        if *self.imp().media_gate_key.borrow() == key {
            return;
        }
        self.imp().media_gate_key.replace(key);
        self.forget_reveal();
    }

    pub(super) fn forget_reveal(&self) {
        self.imp().media_revealed.set(false);
        if self.media_hidden() {
            self.set_media_hidden(false);
        }
    }

    pub(crate) fn retry_media(&self, room: Room) {
        self.arm_for_retry();
        avatar::forget_media_failures(&self.image_requests());
        self.fetch_media(room);
    }

    // Resets the in-flight guard too: a fetch that never ends, or a dropped future, would block
    // `fetch_media` for the life of the item.
    fn arm_for_retry(&self) {
        let imp = self.imp();
        imp.media_attempts.set(0);
        imp.media_deferrals.set(0);
        imp.media_defer_rounds.set(0);
        imp.media_in_flight.set(false);
        self.set_media_failed(false);
        self.set_media_deferred(false);
    }

    pub(crate) fn cached_poster(&self, key: &str) -> Option<gdk::Paintable> {
        self.imp()
            .media_poster_image
            .borrow()
            .as_ref()
            .filter(|(held, _)| held == key)
            .map(|(_, paintable)| paintable.clone())
    }

    pub(crate) fn store_poster(&self, key: String, paintable: gdk::Paintable) {
        self.imp()
            .media_poster_image
            .replace(Some((key, paintable)));
    }

    pub(crate) fn note_row_bound(&self, bound: bool) {
        let binds = &self.imp().row_binds;
        binds.set(if bound {
            binds.get().saturating_add(1)
        } else {
            binds.get().saturating_sub(1)
        });
    }

    pub(crate) fn release_far_media(&self) -> bool {
        if self.imp().row_binds.get() > 0 {
            return false;
        }
        let had_poster = self.imp().media_poster_image.replace(None).is_some();
        if self.media_image().is_none() {
            return had_poster;
        }
        self.set_media_image(None::<gdk::Paintable>);
        self.imp().media_source_key.replace(None);
        self.imp().media_attempts.set(0);
        true
    }

    pub(super) fn current_media_key(&self) -> Option<String> {
        use matrix_sdk::media::UniqueKey;
        self.image_sources()
            .map(|(source, _, _)| source.unique_key())
    }

    // The sender's thumbnail comes first as a plain file. A server thumbnail of a remote mxc makes
    // our homeserver scale the original, and some fail.
    fn image_requests(&self) -> Vec<MediaRequestParameters> {
        let Some((source, thumbnail, is_gif)) = self.image_sources() else {
            return Vec::new();
        };
        media_candidates(source, thumbnail, is_gif, image_box(), display_scale())
    }

    fn image_sources(&self) -> Option<(MediaSource, Option<Thumbnail>, bool)> {
        let item = self.imp().item.borrow();
        let event = item.as_ref()?.as_event()?;
        let content = event.content();
        if let Some(sticker) = content.as_sticker() {
            let sticker = sticker.content();
            let info = &sticker.info;
            return Some((
                MediaSource::from(sticker.source.clone()),
                Thumbnail::of(
                    info.thumbnail_source.clone(),
                    info.thumbnail_info.as_deref(),
                ),
                is_animated(info.mimetype.as_deref(), &sticker.body),
            ));
        }
        match content.as_message()?.msgtype() {
            MessageType::Image(image) => {
                let info = image.info.as_ref();
                let gif = is_animated(
                    info.and_then(|info| info.mimetype.as_deref()),
                    image.filename(),
                );
                let thumbnail = info.and_then(|info| {
                    Thumbnail::of(
                        info.thumbnail_source.clone(),
                        info.thumbnail_info.as_deref(),
                    )
                });
                Some((image.source.clone(), thumbnail, gif))
            }
            _ => None,
        }
    }

    fn declared_mimetype(&self) -> Option<String> {
        let item = self.imp().item.borrow();
        let content = item
            .as_ref()
            .and_then(|item| item.as_event())
            .map(matrix_sdk_ui::timeline::EventTimelineItem::content)?;
        if let Some(sticker) = content.as_sticker() {
            return sticker.content().info.mimetype.clone();
        }
        match content
            .as_message()
            .map(matrix_sdk_ui::timeline::Message::msgtype)
        {
            Some(MessageType::Image(image)) => {
                image.info.as_ref().and_then(|info| info.mimetype.clone())
            }
            _ => None,
        }
    }

    fn is_animated_image(&self) -> bool {
        let item = self.imp().item.borrow();
        let Some(content) = item
            .as_ref()
            .and_then(|item| item.as_event())
            .map(matrix_sdk_ui::timeline::EventTimelineItem::content)
        else {
            return false;
        };
        if let Some(sticker) = content.as_sticker() {
            let sticker = sticker.content();
            return is_animated(sticker.info.mimetype.as_deref(), &sticker.body);
        }
        let Some(MessageType::Image(content)) = content
            .as_message()
            .map(matrix_sdk_ui::timeline::Message::msgtype)
        else {
            return false;
        };
        is_animated(
            content
                .info
                .as_ref()
                .and_then(|info| info.mimetype.as_deref()),
            content.filename(),
        )
    }
}

fn is_animated(mimetype: Option<&str>, name: &str) -> bool {
    crate::domain::mime_type::is_gif(mimetype) || name.to_ascii_lowercase().ends_with(".gif")
}

/// A picture with no recorded source stays, so a receipt revision doesn't remove a sticker.
pub(super) fn media_is_stale(loaded: Option<&str>, current: Option<&str>) -> bool {
    loaded.is_some_and(|loaded| current != Some(loaded))
}
#[cfg(test)]
mod tests;

fn refetch(
    (client, request): (matrix_sdk::Client, MediaRequestParameters),
) -> futures_util::future::LocalBoxFuture<'static, Option<glib::Bytes>> {
    Box::pin(async move {
        let bytes = crate::support::runtime::spawn_tokio(async move {
            avatar::fetch_image(&client, &request).await
        })
        .await
        .unwrap_or_default();
        bytes.map(glib::Bytes::from_owned)
    })
}

#[cfg(test)]
mod refetch_tests;
