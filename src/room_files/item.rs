use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;
use gtk::gdk;
use matrix_sdk::media::{MediaFormat, MediaRequestParameters};
use matrix_sdk::ruma::events::room::MediaSource;

use crate::matrix::{format_size, FileKind, RoomFile};

mod imp {
    use std::cell::{Cell, OnceCell, RefCell};

    use super::*;

    #[derive(Default, glib::Properties)]
    #[properties(wrapper_type = super::FileObject)]
    pub struct FileObject {
        pub(crate) file: OnceCell<RoomFile>,
        #[property(get, nullable)]
        pub(crate) thumbnail: RefCell<Option<gdk::Paintable>>,
        pub(crate) thumbnail_requested: Cell<bool>,
        pub(crate) thumbnail_misses: Cell<u8>,
        #[property(get)]
        pub(crate) hidden: Cell<bool>,
    }

    impl std::fmt::Debug for FileObject {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("FileObject").finish_non_exhaustive()
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for FileObject {
        const NAME: &'static str = "BreveFileObject";
        type Type = super::FileObject;
    }

    #[glib::derived_properties]
    impl ObjectImpl for FileObject {}
}

glib::wrapper! {
    pub struct FileObject(ObjectSubclass<imp::FileObject>);
}

impl FileObject {
    #[expect(clippy::expect_used, reason = "build invariant")]
    pub(crate) fn new(file: RoomFile) -> Self {
        let obj: Self = glib::Object::new();
        obj.imp().file.set(file).expect("file is set once");
        obj
    }

    #[expect(clippy::expect_used, reason = "build invariant")]
    pub(crate) fn file(&self) -> &RoomFile {
        self.imp().file.get().expect("file is set at construction")
    }

    pub(crate) fn quote_body(&self) -> String {
        let file = self.file();
        let name = crate::support::chars::visible(&file.file_name);
        match file.size {
            Some(size) => format!("{name} ({})", format_size(size)),
            None => name,
        }
    }

    pub(crate) fn subtitle(&self) -> String {
        let file = self.file();
        let mut parts = Vec::new();
        if let Some(size) = file.size {
            parts.push(format_size(size));
        }
        if let Some(mime) = &file.mime {
            parts.push(mime.clone());
        }
        parts.push(file.sender.clone());
        parts.join(" · ")
    }

    pub(crate) fn ensure_thumbnail(&self, room: &matrix_sdk::Room) {
        if self.imp().thumbnail_requested.get() {
            return;
        }
        let gate = self.gate(room);
        self.set_hidden(gate == Thumb::Hide);
        if gate == Thumb::Fetch {
            self.fetch(room, true);
        }
    }

    fn gate(&self, room: &matrix_sdk::Room) -> Thumb {
        use matrix_sdk::media::UniqueKey;
        let file = self.file();
        thumb_gate(
            file,
            crate::matrix::media_preview::media_allowed(room, false),
            file.sender_id == room.own_user_id().as_str(),
            crate::matrix::media_preview::revealed(room.room_id(), &file.source.unique_key()),
        )
    }

    pub(crate) fn fetch_thumbnail(&self, room: &matrix_sdk::Room) {
        self.fetch(room, false);
    }

    fn fetch(&self, room: &matrix_sdk::Room, recheck: bool) {
        if self.imp().thumbnail_requested.get() {
            return;
        }
        self.set_hidden(false);
        self.imp().thumbnail_requested.set(true);
        let Some(source) = thumbnail_source(self.file()) else {
            return;
        };
        let client = room.client();
        let (retry_room, land_room) = (room.clone(), room.clone());
        // A weak reference lets a cell scrolled away mid-fetch drop its object instead of pinning
        // the gallery in memory.
        let weak = self.downgrade();
        glib::spawn_future_local(async move {
            let request = thumbnail_request(source);
            let bytes = crate::support::runtime::spawn_tokio(async move {
                crate::models::fetch_image(&client, &request).await
            })
            .await
            .unwrap_or_default();
            let Some(bytes) = bytes else {
                if let Some(obj) = weak.upgrade() {
                    obj.thumbnail_missed(&retry_room);
                }
                return;
            };
            let Some(paintable) = crate::models::decode_paintable_capped(bytes, CELL_PX * 2).await
            else {
                return;
            };
            if let Some(obj) = weak.upgrade() {
                obj.land_thumbnail(&land_room, paintable, recheck);
            }
        });
    }

    // The settings can hide the file while its fetch runs.
    fn land_thumbnail(&self, room: &matrix_sdk::Room, paintable: gdk::Paintable, recheck: bool) {
        if recheck && self.gate(room) == Thumb::Hide {
            self.imp().thumbnail_requested.set(false);
            self.set_hidden(true);
            return;
        }
        self.imp().thumbnail.replace(Some(paintable));
        self.notify("thumbnail");
    }
}

const THUMBNAIL_TRIES: u8 = 3;
const THUMBNAIL_RETRY_SECS: u32 = 20;

fn asks_again(misses: u8) -> bool {
    misses < THUMBNAIL_TRIES
}

impl FileObject {
    fn thumbnail_missed(&self, room: &matrix_sdk::Room) {
        let imp = self.imp();
        imp.thumbnail_requested.set(false);
        let misses = imp.thumbnail_misses.get().saturating_add(1);
        imp.thumbnail_misses.set(misses);
        if !asks_again(misses) {
            return;
        }
        let (weak, room) = (self.downgrade(), room.clone());
        glib::timeout_add_seconds_local_once(THUMBNAIL_RETRY_SECS, move || {
            if let Some(obj) = weak.upgrade() {
                obj.retry_thumbnail(&room);
            }
        });
    }

    fn retry_thumbnail(&self, room: &matrix_sdk::Room) {
        self.ensure_thumbnail(room);
    }

    pub(crate) fn show(&self, room: &matrix_sdk::Room) {
        use matrix_sdk::media::UniqueKey;
        crate::matrix::media_preview::reveal(room.room_id(), &self.file().source.unique_key());
        self.ensure_thumbnail(room);
    }

    pub(crate) fn follow_policy(&self, room: &matrix_sdk::Room) {
        if regates(self.imp().thumbnail_requested.get(), self.hidden()) {
            self.ensure_thumbnail(room);
        }
    }

    fn set_hidden(&self, hidden: bool) {
        if self.imp().hidden.replace(hidden) != hidden {
            self.notify("hidden");
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Thumb {
    Fetch,
    Hide,
    Icon,
}

/// A policy change then fetches only files a cell bound, not every file in the store.
pub(crate) fn regates(requested: bool, hidden: bool) -> bool {
    hidden && !requested
}

/// `verdict` is the room's media preview setting for another sender. `None` means unknown and
/// hides.
pub(crate) fn thumb_gate(
    file: &RoomFile,
    verdict: Option<bool>,
    own: bool,
    revealed: bool,
) -> Thumb {
    if thumbnail_source(file).is_none() {
        Thumb::Icon
    } else if own || revealed || verdict == Some(true) {
        Thumb::Fetch
    } else {
        Thumb::Hide
    }
}

pub(crate) fn show_label(kind: FileKind) -> Option<String> {
    match kind {
        FileKind::Video => Some(gettext("Show Video")),
        FileKind::Image | FileKind::Gif => Some(gettext("Show Image")),
        FileKind::Audio | FileKind::Document => None,
    }
}

fn thumbnail_source(file: &RoomFile) -> Option<MediaSource> {
    match file.kind {
        FileKind::Image | FileKind::Gif => Some(file.source.clone()),
        FileKind::Video => file.thumbnail_source.clone(),
        FileKind::Audio | FileKind::Document => None,
    }
}

// Server scaling also transcodes to something that decodes. An encrypted source has no thumbnail
// endpoint.
fn thumbnail_request(source: MediaSource) -> MediaRequestParameters {
    use matrix_sdk::media::MediaThumbnailSettings;
    use matrix_sdk::ruma::api::client::media::get_content_thumbnail::v3::Method;
    use matrix_sdk::ruma::UInt;

    let format = match &source {
        MediaSource::Plain(_) => MediaFormat::Thumbnail(MediaThumbnailSettings::with_method(
            Method::Scale,
            UInt::from(THUMBNAIL_PX),
            UInt::from(THUMBNAIL_PX),
        )),
        MediaSource::Encrypted(_) => MediaFormat::File,
    };
    MediaRequestParameters { source, format }
}

const THUMBNAIL_PX: u32 = 256;

pub(crate) const CELL_PX: i32 = 128;

#[cfg(test)]
mod tests {
    #[test]
    fn missed_thumbnail_retried_few_times() {
        assert!(super::asks_again(1));
        assert!(super::asks_again(super::THUMBNAIL_TRIES - 1));
        assert!(!super::asks_again(super::THUMBNAIL_TRIES));
    }

    use super::*;

    fn file(kind: FileKind) -> RoomFile {
        RoomFile {
            file_name: "shot.png".to_owned(),
            mime: Some("image/png".to_owned()),
            size: Some(2048),
            source: MediaSource::Plain(matrix_sdk::ruma::OwnedMxcUri::from("mxc://hs/full")),
            ..crate::test_support::room_file(kind)
        }
    }

    #[matrix_sdk_test::async_test]
    async fn test_retry_follows_preview_setting() {
        let (_server, room) =
            crate::test_support::mock_server_room(matrix_sdk::ruma::room_id!("!files:localhost"))
                .await;
        let object = FileObject::new(file(FileKind::Image));
        // With no settings known, another user's media hides.
        object.retry_thumbnail(&room);
        assert!(object.hidden());
        assert!(!object.imp().thumbnail_requested.get());
    }

    #[matrix_sdk_test::async_test]
    async fn test_late_thumbnail_hidden_until_allowed() {
        let (_server, room) =
            crate::test_support::mock_server_room(matrix_sdk::ruma::room_id!("!files:localhost"))
                .await;
        let object = FileObject::new(file(FileKind::Image));
        object.imp().thumbnail_requested.set(true);
        // With no settings known, another user's media hides.
        object.land_thumbnail(&room, gdk::Paintable::new_empty(4, 4), true);
        assert!(object.thumbnail().is_none());
        assert!(object.hidden());
        assert!(
            !object.imp().thumbnail_requested.get(),
            "later Show refetches"
        );

        object.land_thumbnail(&room, gdk::Paintable::new_empty(4, 4), false);
        assert!(object.thumbnail().is_some());
    }

    #[test]
    fn images_and_posters_fetch_thumbnail() {
        assert!(thumbnail_source(&file(FileKind::Image)).is_some());
        assert!(thumbnail_source(&file(FileKind::Gif)).is_some());
        assert!(thumbnail_source(&file(FileKind::Audio)).is_none());
        assert!(thumbnail_source(&file(FileKind::Document)).is_none());
        let mut video = file(FileKind::Video);
        assert!(thumbnail_source(&video).is_none(), "no poster, no fetch");
        video.thumbnail_source = Some(MediaSource::Plain(matrix_sdk::ruma::OwnedMxcUri::from(
            "mxc://hs/poster",
        )));
        assert!(thumbnail_source(&video).is_some());
    }

    #[test]
    fn thumbnail_fetch_follows_settings() {
        let image = file(FileKind::Image);
        let gif = file(FileKind::Gif);
        assert_eq!(thumb_gate(&gif, Some(true), false, false), Thumb::Fetch);
        assert_eq!(thumb_gate(&gif, Some(false), false, false), Thumb::Hide);
        assert_eq!(thumb_gate(&gif, None, true, false), Thumb::Fetch);
        assert_eq!(thumb_gate(&image, Some(true), false, false), Thumb::Fetch);
        assert_eq!(thumb_gate(&image, Some(false), false, false), Thumb::Hide);
        assert_eq!(thumb_gate(&image, None, false, false), Thumb::Hide);
        assert_eq!(thumb_gate(&image, Some(false), true, false), Thumb::Fetch);
        assert_eq!(thumb_gate(&image, None, true, false), Thumb::Fetch);
        assert_eq!(thumb_gate(&image, Some(false), false, true), Thumb::Fetch);
        assert_eq!(thumb_gate(&image, None, false, true), Thumb::Fetch);
    }

    #[test]
    fn no_thumbnail_files_keep_icon() {
        for kind in [FileKind::Audio, FileKind::Document, FileKind::Video] {
            let f = file(kind);
            for verdict in [None, Some(false), Some(true)] {
                for (own, revealed) in [(false, false), (true, false), (false, true)] {
                    assert_eq!(thumb_gate(&f, verdict, own, revealed), Thumb::Icon);
                }
            }
        }
        let mut video = file(FileKind::Video);
        video.thumbnail_source = Some(MediaSource::Plain(matrix_sdk::ruma::OwnedMxcUri::from(
            "mxc://hs/poster",
        )));
        assert_eq!(thumb_gate(&video, Some(false), false, false), Thumb::Hide);
        assert_eq!(thumb_gate(&video, None, false, false), Thumb::Hide);
        assert_eq!(thumb_gate(&video, Some(false), true, false), Thumb::Fetch);
        assert_eq!(thumb_gate(&video, Some(true), false, false), Thumb::Fetch);
    }

    #[test]
    fn regate_only_hidden_unfetched_files() {
        assert!(regates(false, true), "hidden file fetches");
        assert!(!regates(true, true), "no second fetch");
        assert!(!regates(true, false), "a fetched file stays");
        assert!(!regates(false, false), "gates on first bind");
    }

    #[test]
    fn show_label_names_kind() {
        assert_eq!(show_label(FileKind::Image).as_deref(), Some("Show Image"));
        assert_eq!(show_label(FileKind::Gif).as_deref(), Some("Show Image"));
        assert_eq!(show_label(FileKind::Video).as_deref(), Some("Show Video"));
        assert_eq!(show_label(FileKind::Audio), None);
        assert_eq!(show_label(FileKind::Document), None);
    }

    #[test]
    fn plain_scales_encrypted_fetches_file() {
        let plain = thumbnail_request(MediaSource::Plain(matrix_sdk::ruma::OwnedMxcUri::from(
            "mxc://hs/a",
        )));
        assert!(
            matches!(plain.format, MediaFormat::Thumbnail(_)),
            "plain image scaled server-side"
        );
        let a = |n: usize| "A".repeat(n);
        let encrypted: matrix_sdk::ruma::events::room::EncryptedFile =
            serde_json::from_value(serde_json::json!({
                "url": "mxc://hs/e",
                "key": {
                    "kty": "oct",
                    "key_ops": ["encrypt", "decrypt"],
                    "alg": "A256CTR",
                    "k": a(43),
                    "ext": true
                },
                "iv": a(22),
                "hashes": { "sha256": a(43) },
                "v": "v2"
            }))
            .expect("an encrypted file");
        let request = thumbnail_request(MediaSource::Encrypted(Box::new(encrypted)));
        assert!(
            matches!(request.format, MediaFormat::File),
            "no thumbnail endpoint"
        );
    }

    #[test]
    fn quoted_name_drops_overrides_newlines() {
        skip_without_gtk!();
        let mut named = file(FileKind::Document);
        named.file_name = "\u{202E}gpj.exe\nsecond line".to_owned();
        named.size = None;
        let body = FileObject::new(named).quote_body();
        assert!(!body.contains('\u{202E}'));
        assert!(!body.contains('\n'));
    }

    #[test]
    fn subtitle_orders_size_type_sender() {
        skip_without_gtk!();
        let obj = FileObject::new(file(FileKind::Image));
        assert_eq!(obj.subtitle(), "2.0\u{a0}KiB · image/png · Alice");

        let mut bare = file(FileKind::Document);
        bare.size = None;
        bare.mime = None;
        assert_eq!(FileObject::new(bare).subtitle(), "Alice");
    }

    #[test]
    fn thumbnail_guard_claims_once() {
        skip_without_gtk!();
        let obj = FileObject::new(file(FileKind::Image));
        assert!(!obj.imp().thumbnail_requested.get());
        // Mirrors the guard in `ensure_thumbnail`. The first bind claims the fetch and later binds
        // find it claimed.
        assert!(!obj.imp().thumbnail_requested.replace(true));
        assert!(obj.imp().thumbnail_requested.replace(true));
    }
}
