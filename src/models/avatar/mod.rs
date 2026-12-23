use crate::support::image_size::{header_size, known_size, too_many_pixels};
use std::time::Duration;

use glib::Bytes;
use gtk::gdk;
use gtk::prelude::Cast;
use matrix_sdk::media::{MediaFormat, MediaRequestParameters, MediaThumbnailSettings};
use matrix_sdk::ruma::api::client::media::get_content_thumbnail::v3::Method;
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk::ruma::{MxcUri, OwnedMxcUri, UInt, UserId};
use matrix_sdk::{Client, Room};

use std::cell::Cell;

mod animated;
pub(crate) mod frames;
mod giveup;
mod retry;
mod sender_avatar;
pub(crate) use retry::full_file_fallback;
use retry::*;
mod suppression;

pub(crate) use animated::{motion_allowed, refresh_avatar_motion, set_avatar_motion};
pub(crate) use sender_avatar::{sender_avatar, SenderAvatar};
pub(crate) use suppression::{defer_backoff, forget_all_media_failures, forget_media_failures};
use suppression::{
    deferred_for, mxc_failed_recently, note_mxc_deferred, note_mxc_failed, note_server_deferred,
    note_server_ok, reserve_drain_slot, server_gate, uri_gate, MXC_DEFER_TTL, SERVER_DEFER_TTL,
    TRANSIENT_RETRY_DELAY,
};

pub(crate) use crate::matrix::media_limiter::media_in_cooldown;
use crate::matrix::media_limiter::{
    definitive_server_error, gave_up, malformed_media_uri, media_permit, note_media_ok,
    note_rate_limited, rate_limit, remote_rate_limit, wait_for_window, with_limiter_marked,
    WaitLimit,
};

const SIZE: u32 = 64;

const MEDIA_RETRIES: u8 = 2;
// The timeout applies per attempt. A stalled request would otherwise hold one of the eight shared
// permits.
const MEDIA_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const MEDIA_RATE_LIMIT_ROUNDS: u8 = 2;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Deferral {
    pub(crate) retry_after: Duration,
    /// False when the deferral sent no request and must not use up the row's retries.
    pub(crate) asked: bool,
}

impl Deferral {
    fn waiting(retry_after: Duration) -> Self {
        Self {
            retry_after,
            asked: false,
        }
    }

    fn refused(retry_after: Duration) -> Self {
        Self {
            retry_after,
            asked: true,
        }
    }

    pub(crate) fn soonest(self, other: Self) -> Self {
        Self {
            retry_after: self.retry_after.min(other.retry_after),
            asked: self.asked || other.asked,
        }
    }
}

#[derive(Debug)]
pub(crate) enum ImageFetch {
    Loaded(Vec<u8>),
    Deferred(Deferral),
    Failed,
}

pub(crate) async fn fetch_image(
    client: &Client,
    request: &MediaRequestParameters,
) -> Option<Vec<u8>> {
    match fetch_image_outcome(client, request).await {
        ImageFetch::Loaded(bytes) => Some(bytes),
        ImageFetch::Deferred(_) | ImageFetch::Failed => None,
    }
}

pub(crate) async fn fetch_image_outcome(
    client: &Client,
    request: &MediaRequestParameters,
) -> ImageFetch {
    let url = crate::matrix::source_mxc(&request.source);
    // Merge identical fetches. The gate holder sends the request, and the others read the
    // cache or the remembered result.
    let gate = uri_gate(url);
    let _held = gate.lock().await;
    // Cache first: a file can arrive by another path, and a remembered failure must not hide cached
    // bytes.
    if let Some(bytes) = cached_media(client, request).await {
        note_image_loaded(url);
        return ImageFetch::Loaded(bytes);
    }
    if giveup::given_up(url) || mxc_failed_recently(url) {
        return ImageFetch::Failed;
    }
    if let Some(left) = deferred_for(url) {
        return ImageFetch::Deferred(Deferral::waiting(reserve_drain_slot(url, left)));
    }
    let turn = HostTurn::for_uri(url);
    let first = match fetch_media_content(client, request, &turn).await {
        Ok(bytes) => {
            note_image_loaded(url);
            return ImageFetch::Loaded(bytes);
        }
        Err(error) => error,
    };
    let usable_fallback = !malformed_media_uri(&first) && !remote_rate_limit(&first);
    let Some(full) = full_file_fallback(request).filter(|_| usable_fallback) else {
        return note_failure(client, url, &first);
    };
    match fetch_media_content(client, &full, &turn).await {
        Ok(bytes) => {
            note_image_loaded(url);
            ImageFetch::Loaded(bytes)
        }
        Err(error) => note_failure(client, url, &error),
    }
}

fn note_image_loaded(url: &MxcUri) {
    giveup::note_loaded(url);
    note_server_ok(url);
}

fn note_host_fault(client: &Client, url: &MxcUri, error: &matrix_sdk::Error) {
    if giveup::host_fault(error) {
        let home = client.user_id().map(|id| id.server_name().to_string());
        giveup::note_host_fault(url, home.as_deref());
    }
}

fn note_failure(client: &Client, url: &MxcUri, error: &matrix_sdk::Error) -> ImageFetch {
    if queued_deferral(error) {
        let left = deferred_for(url).unwrap_or(SERVER_DEFER_TTL);
        return ImageFetch::Deferred(Deferral::waiting(reserve_drain_slot(url, left)));
    }
    if remote_rate_limit(error) {
        note_host_fault(client, url, error);
        note_mxc_deferred(url);
        note_server_deferred(url);
        let left = deferred_for(url).unwrap_or(MXC_DEFER_TTL.max(SERVER_DEFER_TTL));
        return ImageFetch::Deferred(Deferral::refused(reserve_drain_slot(url, left)));
    }
    if definitive_server_error(error) {
        note_host_fault(client, url, error);
        note_mxc_failed(url);
        return ImageFetch::Failed;
    }
    ImageFetch::Deferred(Deferral::refused(reserve_drain_slot(
        url,
        TRANSIENT_RETRY_DELAY,
    )))
}

// Asks for an animated thumbnail (Matrix 1.11). Servers without support ignore it, and one cached
// file serves both.
fn thumbnail() -> MediaFormat {
    let mut settings =
        MediaThumbnailSettings::with_method(Method::Crop, UInt::from(SIZE), UInt::from(SIZE));
    settings.animated = true;
    MediaFormat::Thumbnail(settings)
}

async fn avatar_thumbnail(client: &Client, url: &MxcUri) -> Option<Vec<u8>> {
    match avatar_thumbnail_outcome(client, url).await {
        ImageFetch::Loaded(bytes) => Some(bytes),
        ImageFetch::Deferred(_) | ImageFetch::Failed => None,
    }
}

async fn avatar_thumbnail_outcome(client: &Client, url: &MxcUri) -> ImageFetch {
    let request = MediaRequestParameters {
        source: MediaSource::Plain(url.to_owned()),
        format: thumbnail(),
    };
    fetch_image_outcome(client, &request).await
}

pub(crate) fn outcome_spends_attempt(outcome: &ImageFetch) -> bool {
    !matches!(outcome, ImageFetch::Deferred(deferral) if !deferral.asked)
}

pub(crate) fn outcome_deferral(outcome: &ImageFetch) -> Option<Deferral> {
    match outcome {
        ImageFetch::Deferred(deferral) => Some(*deferral),
        ImageFetch::Loaded(_) | ImageFetch::Failed => None,
    }
}

/// Only this timer retries: a quiet row gets no `Set`, and a settled list doesn't rebind.
pub(crate) fn retry_deferred(
    rounds: &Cell<u8>,
    deferral: Deferral,
    retry: impl FnOnce() + 'static,
) {
    const MAX_AVATAR_DEFER_ROUNDS: u8 = 8;

    let done = rounds.get().saturating_add(1);
    rounds.set(done);
    if done < MAX_AVATAR_DEFER_ROUNDS {
        glib::timeout_add_local_once(deferral.retry_after, retry);
    }
}

pub(crate) async fn room_avatar(room: &Room) -> Option<Vec<u8>> {
    match room_avatar_outcome(room).await {
        ImageFetch::Loaded(bytes) => Some(bytes),
        ImageFetch::Deferred(_) | ImageFetch::Failed => None,
    }
}

pub(crate) async fn room_avatar_outcome(room: &Room) -> ImageFetch {
    if let Some(url) = room.avatar_url() {
        match room_avatar_url_outcome(room, &url).await {
            ImageFetch::Loaded(bytes) => return ImageFetch::Loaded(bytes),
            deferred @ ImageFetch::Deferred(_) => return deferred,
            ImageFetch::Failed => {}
        }
    }
    if room.is_dm() {
        // The synced room summary has the newest avatar. The member event can lag behind.
        if let Some(url) = partner_avatar_url(room) {
            return avatar_thumbnail_outcome(&room.client(), &url).await;
        }
        if let Some(partner) = crate::matrix::dm_partner(room) {
            // On a cold start the profile is often not cached, so use the synced lookup.
            return member_avatar_synced_outcome(room, &partner).await;
        }
    }
    ImageFetch::Failed
}

pub(crate) fn partner_avatar_url(room: &Room) -> Option<matrix_sdk::ruma::OwnedMxcUri> {
    let partner = crate::matrix::dm_partner(room)?;
    room.clone_info()
        .heroes()
        .iter()
        .find(|hero| hero.user_id == partner)
        .and_then(|hero| hero.avatar_url.clone())
}

// A server thumbnail of a GIF or WebP can come back still, so a small one is fetched whole.
async fn room_avatar_url_outcome(room: &Room, url: &MxcUri) -> ImageFetch {
    let whole = room.avatar_info().is_some_and(|info| {
        crate::domain::avatar_motion::wants_whole_file(
            info.mimetype.as_deref(),
            info.size.map(u64::from),
        )
    });
    if !whole {
        return avatar_thumbnail_outcome(&room.client(), url).await;
    }
    let request = MediaRequestParameters {
        source: MediaSource::Plain(url.to_owned()),
        format: MediaFormat::File,
    };
    fetch_image_outcome(&room.client(), &request).await
}

pub(crate) async fn profile_avatar_bytes(
    client: &Client,
    url: &MxcUri,
    edge: u32,
    crop: bool,
) -> Option<Vec<u8>> {
    let method = if crop { Method::Crop } else { Method::Scale };
    let mut settings =
        MediaThumbnailSettings::with_method(method, UInt::from(edge), UInt::from(edge));
    settings.animated = true;
    let request = MediaRequestParameters {
        source: MediaSource::Plain(url.to_owned()),
        format: MediaFormat::Thumbnail(settings),
    };
    match fetch_image_outcome(client, &request).await {
        ImageFetch::Loaded(bytes) => Some(bytes),
        ImageFetch::Deferred(_) | ImageFetch::Failed => None,
    }
}

pub(crate) async fn member_avatar(room: &Room, user_id: &UserId) -> Option<Vec<u8>> {
    let member = room.get_member_no_sync(user_id).await.ok().flatten()?;
    avatar_thumbnail(&room.client(), member.avatar_url()?).await
}

/// A profile the homeserver didn't return is [`ImageFetch::Deferred`], and a member without an
/// avatar is [`ImageFetch::Failed`].
pub(crate) async fn member_avatar_synced_outcome(room: &Room, user_id: &UserId) -> ImageFetch {
    let client = room.client();
    let url = match room.get_member_no_sync(user_id).await.ok().flatten() {
        Some(member) => member.avatar_url().map(ToOwned::to_owned),
        None => match crate::matrix::profile_avatar(&client, user_id).await {
            crate::matrix::ProfileAvatar::Unknown => {
                return ImageFetch::Deferred(Deferral::waiting(MEMBER_SYNC_RETRY));
            }
            crate::matrix::ProfileAvatar::Absent => None,
            crate::matrix::ProfileAvatar::Present(url) => Some(url),
        },
    };
    match url {
        Some(url) => avatar_thumbnail_outcome(&client, &url).await,
        None => ImageFetch::Failed,
    }
}

const MEMBER_SYNC_RETRY: Duration = Duration::from_secs(2);

pub(crate) async fn mxc_thumbnail(
    client: &Client,
    mxc: &matrix_sdk::ruma::MxcUri,
) -> Option<Vec<u8>> {
    let gate = uri_gate(mxc);
    let _held = gate.lock().await;
    if mxc_failed_recently(mxc) {
        return None;
    }
    let request = MediaRequestParameters {
        source: matrix_sdk::ruma::events::room::MediaSource::Plain(mxc.to_owned()),
        format: thumbnail(),
    };
    match fetch_media_content(client, &request, &HostTurn::for_uri(mxc)).await {
        Ok(bytes) => Some(bytes),
        Err(error) => {
            if definitive_server_error(&error) {
                note_host_fault(client, mxc, &error);
                note_mxc_failed(mxc);
            }
            None
        }
    }
}

/// Longest edge in px of an inline media texture. Encrypted rooms have no server thumbnail, so the
/// decode does the capping.
pub(crate) const MEDIA_EDGE: i32 = 1280;
const LOW_MEDIA_EDGE: i32 = 800;

fn media_edge() -> i32 {
    if crate::support::performance::active() {
        LOW_MEDIA_EDGE
    } else {
        MEDIA_EDGE
    }
}
pub(crate) const PREVIEW_EDGE: i32 = 256;
const AVATAR_EDGE: i32 = 512;

fn capped_size(width: i32, height: i32, max_edge: i32) -> Option<(i32, i32)> {
    if width <= 0 || height <= 0 || width.max(height) <= max_edge {
        return None;
    }
    let scale = f64::from(max_edge) / f64::from(width.max(height));
    #[expect(clippy::cast_possible_truncation)]
    let capped = |edge: i32| (f64::from(edge) * scale).round().max(1.0) as i32;
    Some((capped(width), capped(height)))
}

// Pixel limit for a full-size GDK decode with no scaling. 16 MP is a 64 MB texture.
const MAX_UNSCALED_PIXELS: i64 = 16_000_000;

fn too_many_unscaled(width: i32, height: i32) -> bool {
    i64::from(width) * i64::from(height) > MAX_UNSCALED_PIXELS
}

enum Decoded {
    Bitmap(gdk_pixbuf::Pixbuf),
    TooLarge,
    Unreadable,
}

fn decode_capped(bytes: &[u8], max_edge: i32) -> Decoded {
    use gdk_pixbuf::prelude::PixbufLoaderExt;

    // The loaders decode in full before `size-prepared` can refuse the size.
    match header_size(bytes) {
        Some((width, height)) if too_many_pixels(width, height) => return Decoded::TooLarge,
        Some(_) => {}
        None => return Decoded::Unreadable,
    }
    let loader = gdk_pixbuf::PixbufLoader::new();
    loader.connect_size_prepared(move |loader, width, height| {
        if let Some((width, height)) = capped_size(width, height, max_edge) {
            loader.set_size(width, height);
        }
    });
    let read = loader.write(bytes).and_then(|()| loader.close());
    match read.ok().and_then(|()| loader.pixbuf()) {
        Some(pixbuf) => Decoded::Bitmap(pixbuf),
        None => Decoded::Unreadable,
    }
}

/// An image over [`crate::support::image_size::MAX_PIXELS`] is refused before its pixels decode.
pub(crate) fn pixbuf_capped(bytes: &[u8], max_edge: i32) -> Option<gdk_pixbuf::Pixbuf> {
    match decode_capped(bytes, max_edge) {
        Decoded::Bitmap(pixbuf) => Some(pixbuf),
        Decoded::TooLarge | Decoded::Unreadable => None,
    }
}

fn texture_capped(bytes: &[u8], max_edge: i32) -> Option<gdk::Texture> {
    let texture = match decode_capped(bytes, max_edge) {
        Decoded::Bitmap(pixbuf) => gdk::Texture::for_pixbuf(&pixbuf),
        Decoded::TooLarge => return None,
        Decoded::Unreadable => {
            let (width, height) = known_size(bytes)?;
            if too_many_unscaled(width, height) {
                return None;
            }
            gdk::Texture::from_bytes(&Bytes::from(bytes)).ok()?
        }
    };
    crate::support::metrics::note_texture_decode();
    Some(texture)
}

pub(crate) async fn decode_paintable(bytes: Vec<u8>) -> Option<gdk::Paintable> {
    decode_paintable_capped(bytes, media_edge()).await
}

pub(crate) async fn texture_capped_async(bytes: Vec<u8>, max_edge: i32) -> Option<gdk::Texture> {
    crate::support::runtime::spawn_decode(move || texture_capped(&bytes, max_edge))
        .await
        .unwrap_or_default()
}

pub(crate) async fn decode_paintable_capped(
    bytes: Vec<u8>,
    max_edge: i32,
) -> Option<gdk::Paintable> {
    crate::support::runtime::spawn_decode(move || texture_capped(&bytes, max_edge))
        .await
        .unwrap_or_default()
        .map(Cast::upcast)
}

const AVATAR_CACHE_LIMIT: usize = 256;

const AVATAR_CACHE_KEPT_BYTES: usize = 32 * 1024 * 1024;

type AvatarKey = (usize, u64);

fn avatar_key(bytes: &[u8]) -> AvatarKey {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    (bytes.len(), hasher.finish())
}

#[derive(Default)]
struct AvatarCache {
    paintables: std::collections::HashMap<AvatarKey, (gdk::Paintable, usize)>,
    order: std::collections::VecDeque<AvatarKey>,
    kept: usize,
}

impl AvatarCache {
    fn get(&self, key: &AvatarKey) -> Option<gdk::Paintable> {
        self.paintables
            .get(key)
            .map(|(paintable, _)| paintable.clone())
    }

    fn insert(&mut self, key: AvatarKey, paintable: gdk::Paintable, kept: usize) {
        if let Some((_, old)) = self.paintables.insert(key, (paintable, kept)) {
            self.kept = self.kept - old + kept;
        } else {
            self.kept += kept;
            self.order.push_back(key);
        }
        while self.order.len() > AVATAR_CACHE_LIMIT {
            if let Some(oldest) = self.order.pop_front() {
                self.forget(&oldest);
            }
        }
        while self.kept > AVATAR_CACHE_KEPT_BYTES {
            let Some(at) = self
                .order
                .iter()
                .position(|key| self.paintables.get(key).is_some_and(|(_, kept)| *kept > 0))
            else {
                break;
            };
            if let Some(oldest) = self.order.remove(at) {
                self.forget(&oldest);
            }
        }
    }

    fn forget(&mut self, key: &AvatarKey) {
        if let Some((_, kept)) = self.paintables.remove(key) {
            self.kept -= kept;
        }
    }
}

thread_local! {
    // One paintable per avatar image, so an animation has one frame timer.
    static AVATAR_CACHE: std::cell::RefCell<AvatarCache> = std::cell::RefCell::default();
}

pub(crate) async fn decode_avatar(bytes: Vec<u8>) -> Option<gdk::Paintable> {
    let key = avatar_key(&bytes);
    if let Some(hit) = AVATAR_CACHE.with(|cache| cache.borrow().get(&key)) {
        return Some(hit);
    }
    let animated = animated::decode_animated(&bytes).await;
    let (paintable, kept) = match animated {
        Some(animation) => (animation, bytes.len()),
        None => (decode_paintable_capped(bytes, AVATAR_EDGE).await?, 0),
    };
    AVATAR_CACHE.with(|cache| cache.borrow_mut().insert(key, paintable.clone(), kept));
    Some(paintable)
}

pub(crate) fn should_fetch_media(has_media: bool, attempts: u8, max_attempts: u8) -> bool {
    !has_media && attempts < max_attempts
}

/// False means a rate-limit cooldown, so the attempt did not count and must not be refunded.
pub(crate) fn spend_attempt(attempts: &Cell<u8>) -> bool {
    if media_in_cooldown() {
        return false;
    }
    attempts.set(attempts.get().saturating_add(1));
    true
}

#[cfg(test)]
mod tests;
