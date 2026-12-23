use gettextrs::gettext;

use super::*;

mod risk;

fn media_box(sticker: bool) -> (i32, i32) {
    let metrics = crate::appearance::metrics();
    if sticker {
        (metrics.sticker_max_w, metrics.sticker_max_h)
    } else {
        (metrics.image_max_w, metrics.image_max_h)
    }
}

/// Request only height: a `Picture` in a list row measures 0 without one, and a stable height stops
/// a send bouncing the timeline.
pub(super) fn apply_media(
    clamp: &adw::Clamp,
    picture: &gtk::Picture,
    retry: &gtk::Button,
    retry_content: &adw::ButtonContent,
    play: &gtk::Button,
    item: &TimelineItemObject,
) {
    let sticker = item.sticker();
    if let Some(paintable) = item.media_image() {
        retry.set_visible(false);
        let (width, height) = inline_image_dimensions(&paintable, sticker);
        cap_media_width(clamp, width);
        picture.set_size_request(-1, height);
        picture.set_paintable(Some(&paintable));
        set_animation_badge(play, &paintable);
        clamp.set_visible(true);
    } else if let Some(notice) = notice_of(item) {
        retry_content.set_icon_name(notice.icon);
        retry_content.set_label(&notice.label);
        crate::support::widgets::name_control(retry, &notice.tooltip);
        picture.set_paintable(gdk::Paintable::NONE);
        picture.set_size_request(-1, -1);
        play.set_visible(false);
        clamp.set_visible(false);
        retry.set_visible(true);
    } else if let Some((width, height)) = item.image_dims() {
        retry.set_visible(false);
        play.set_visible(false);
        // Reserve the final height from the declared size so the row doesn't grow on load.
        let (width, height) = scaled_dimensions(width, height, sticker);
        cap_media_width(clamp, width);
        picture.set_size_request(-1, height);
        picture.set_paintable(gdk::Paintable::NONE);
        clamp.set_visible(true);
    } else {
        retry.set_visible(false);
        play.set_visible(false);
        picture.set_paintable(gdk::Paintable::NONE);
        picture.set_size_request(-1, -1);
        clamp.set_visible(false);
    }
}

fn notice_of(item: &TimelineItemObject) -> Option<MediaNotice> {
    if item.media_hidden() && item.is_gated_video() {
        return Some(hidden_video_notice());
    }
    missing_notice(
        item.media_hidden(),
        item.media_failed(),
        item.media_deferred(),
    )
}

pub(super) struct MediaNotice {
    pub(super) icon: &'static str,
    pub(super) label: String,
    pub(super) tooltip: String,
}

pub(super) fn missing_notice(hidden: bool, failed: bool, deferred: bool) -> Option<MediaNotice> {
    if hidden {
        Some(hidden_image_notice())
    } else if failed || deferred {
        Some(media_notice(deferred))
    } else {
        None
    }
}

pub(super) fn hidden_image_notice() -> MediaNotice {
    MediaNotice {
        icon: "image-x-generic-symbolic",
        label: gettext("Show Image"),
        tooltip: gettext("Hidden by your media settings. Click to show."),
    }
}

pub(super) fn hidden_video_notice() -> MediaNotice {
    MediaNotice {
        icon: "video-x-generic-symbolic",
        label: gettext("Show Video"),
        tooltip: gettext("Hidden by your media settings. Click to show."),
    }
}

pub(super) fn media_notice(deferred: bool) -> MediaNotice {
    if deferred {
        return MediaNotice {
            icon: "network-cellular-acquiring-symbolic",
            label: gettext("The sender's homeserver is busy. Retrying shortly."),
            tooltip: gettext(
                "The sender's homeserver is rate-limiting image requests. Click to retry.",
            ),
        };
    }
    MediaNotice {
        icon: "image-missing-symbolic",
        label: gettext("Can't get the image. Try again"),
        tooltip: gettext("Couldn't get image from the sender's homeserver. Click to retry."),
    }
}

pub(crate) fn animation_badge_look(playing: bool) -> (&'static str, String) {
    if playing {
        ("media-playback-pause-symbolic", gettext("Pause animation"))
    } else {
        (
            "media-playback-start-symbolic",
            gettext("Play this animation"),
        )
    }
}

/// Autoplay outranks hover, so a moving animation doesn't stop when the pointer leaves.
pub(super) fn hover_drives_animation(autoplay: bool, hover: bool, motion: bool) -> bool {
    hover && !autoplay && motion
}

pub(super) fn set_animation_badge(play: &gtk::Button, paintable: &gdk::Paintable) {
    let Some(animation) = paintable.downcast_ref::<crate::models::AnimatedPaintable>() else {
        play.set_visible(false);
        return;
    };
    let (icon, tooltip) = animation_badge_look(animation.is_playing());
    play.set_icon_name(icon);
    play.set_tooltip_text(Some(&tooltip));
    play.update_property(&[gtk::accessible::Property::Label(&tooltip)]);
    play.set_visible(true);
}

/// Natural width follows `tightening_threshold`, so set both or a portrait image grows too tall.
pub(super) fn cap_media_width(clamp: &adw::Clamp, width: i32) {
    clamp.set_maximum_size(width);
    clamp.set_tightening_threshold(width);
}

const PREVIEW_CARD_HEIGHT: i32 = 84;

pub(super) fn preview_slot(state: u8) -> (bool, bool, i32) {
    match state {
        TimelineItemObject::PREVIEW_PENDING => (true, true, PREVIEW_CARD_HEIGHT),
        TimelineItemObject::PREVIEW_READY => (true, false, -1),
        _ => (false, false, -1),
    }
}

pub(super) fn avatar_look(kind: ItemKind) -> (bool, Option<&'static str>) {
    if kind == ItemKind::Redacted {
        return (false, Some("user-trash-symbolic"));
    }
    (true, None)
}

pub(super) fn inline_image_dimensions(paintable: &gdk::Paintable, sticker: bool) -> (i32, i32) {
    scaled_dimensions(
        paintable.intrinsic_width(),
        paintable.intrinsic_height(),
        sticker,
    )
}

pub(super) fn scaled_dimensions(width: i32, height: i32, sticker: bool) -> (i32, i32) {
    let (max_w, max_h) = media_box(sticker);
    scaled_to(width, height, max_w, max_h)
}

/// `i64` as declared sizes overflow `i32`.
pub(super) fn scaled_to(width: i32, height: i32, max_w: i32, max_h: i32) -> (i32, i32) {
    let width = width.max(1);
    let height = height.max(1);
    if width <= max_w && height <= max_h {
        return (width, height);
    }
    let (w, h) = (i64::from(width), i64::from(height));
    let (box_w, box_h) = (i64::from(max_w), i64::from(max_h));
    if w * box_h >= h * box_w {
        let tall = (box_w * h / w).max(1);
        (max_w, i32::try_from(tall).unwrap_or(max_h))
    } else {
        let wide = (box_h * w / h).max(1);
        (i32::try_from(wide).unwrap_or(max_w), max_h)
    }
}

pub(super) fn download_media_to(
    parent: &impl IsA<gtk::Widget>,
    room: Room,
    source: MediaSource,
    chosen: crate::support::files::Chosen,
) {
    let parent = parent.upcast_ref::<gtk::Widget>().downgrade();
    glib::spawn_future_local(async move {
        // `Chosen` instead of a path: a portal document may have no local file.
        let outcome = match download_media_bytes(room, source).await {
            Ok(bytes) => chosen.write(bytes).await,
            Err(error) => Err(error),
        };
        if let Err(error) = &outcome {
            tracing::warn!(%error, "failed to save attachment");
        }
        let Some(parent) = parent.upgrade() else {
            return;
        };
        let words = if outcome.is_ok() {
            gettext("Attachment saved")
        } else {
            gettext("Breve couldn't save this attachment")
        };
        crate::support::widgets::toast_near(&parent, &words);
    });
}

pub(crate) fn refuses_file(
    parent: &gtk::Widget,
    room: &Room,
    file: &crate::matrix::RoomFile,
    again: impl FnOnce() + 'static,
) -> bool {
    let limit = crate::domain::parental::Limit::PrivateMedia;
    crate::matrix::media_preview::parent_hides_file(room, file)
        && crate::support::parent_prompt::refuses(Some(parent), limit, again)
}

pub(crate) fn save_attachment(
    parent: &impl IsA<gtk::Widget>,
    room: Room,
    file: &crate::matrix::RoomFile,
) {
    let (from, held, kept) = (parent.clone(), room.clone(), file.clone());
    let again = move || save_attachment(&from, held, &kept);
    if refuses_file(parent.upcast_ref(), &room, file, again) {
        return;
    }
    let window = parent.root().and_downcast::<gtk::Window>();
    // Strong until the answer, so the file is written even if the pane closes.
    let (source, parent) = (
        file.source.clone(),
        parent.upcast_ref::<gtk::Widget>().clone(),
    );
    crate::support::files::ask_save(
        window.as_ref(),
        &gettext("Save attachment"),
        &crate::room_files::save_name(&file.file_name),
        move |chosen| download_media_to(&parent, room, source, chosen),
    );
}

pub(crate) fn open_attachment_elsewhere(
    parent: &impl IsA<gtk::Widget>,
    room: Room,
    file: &crate::matrix::RoomFile,
) {
    let (from, held, kept) = (parent.clone(), room.clone(), file.clone());
    let again = move || open_attachment_elsewhere(&from, held, &kept);
    if refuses_file(parent.upcast_ref(), &room, file, again) {
        return;
    }
    let (source, name) = (file.source.clone(), file.file_name.clone());
    let parent = parent.upcast_ref::<gtk::Widget>().downgrade();
    glib::spawn_future_local(async move {
        let path = download_to_cache(room, source, name).await;
        let Some(parent) = parent.upgrade() else {
            return;
        };
        match path {
            Some(path) => open_in_system_app(&parent, &path),
            None => crate::support::widgets::toast_near(
                &parent,
                &gettext("Breve couldn't open this attachment"),
            ),
        }
    });
}

pub(crate) async fn download_media_bytes(
    room: Room,
    source: MediaSource,
) -> Result<Vec<u8>, String> {
    crate::support::runtime::spawn_tokio_try(
        async move { fetch_file(&room.client(), source).await },
    )
    .await
}

pub(super) async fn download_to_cache(
    room: Room,
    source: MediaSource,
    name: String,
) -> Option<std::path::PathBuf> {
    match download_media_bytes(room, source).await {
        Ok(bytes) => write_media_temp_async(name, bytes).await,
        Err(error) => {
            tracing::warn!(%error, "failed to download attachment to file");
            None
        }
    }
}

/// The only place that asks the SDK for a whole attachment, so requests stay under the shared
/// limiter.
pub(crate) async fn fetch_file(
    client: &matrix_sdk::Client,
    source: MediaSource,
) -> Result<Vec<u8>, String> {
    let request = MediaRequestParameters {
        source,
        format: MediaFormat::File,
    };
    client
        .media()
        .get_media_content(&request, true)
        .await
        .map_err(|error| error.to_string())
}

pub(crate) fn open_in_system_app(parent: &impl IsA<gtk::Widget>, path: &std::path::Path) {
    let (again, held) = (parent.clone(), path.to_owned());
    if links_refused(parent.upcast_ref(), move || {
        open_in_system_app(&again, &held);
    }) {
        return;
    }
    crate::support::paths::mark_handed(path);
    hand_over(parent.upcast_ref::<gtk::Widget>(), path);
}

pub(crate) fn open_own_file(parent: &impl IsA<gtk::Widget>, path: &std::path::Path) {
    let (again, held) = (parent.clone(), path.to_owned());
    if links_refused(parent.upcast_ref(), move || open_own_file(&again, &held)) {
        return;
    }
    crate::support::paths::mark_handed(path);
    launch_file(parent.upcast_ref::<gtk::Widget>(), path);
}

fn hand_over(parent: &gtk::Widget, path: &std::path::Path) {
    let (anchor, path, read) = (parent.downgrade(), path.to_owned(), path.to_owned());
    glib::spawn_future_local(async move {
        let risk = crate::support::runtime::spawn_blocking_tokio(move || risk::file_risk(&read))
            .await
            .unwrap_or(Some(risk::Risk::Program));
        let Some(parent) = anchor.upgrade().filter(crate::support::widgets::shown) else {
            return;
        };
        let Some(risk) = risk else {
            launch_file(&parent, &path);
            return;
        };
        let (heading, body) = risk.words();
        crate::support::widgets::confirm_dialog(
            &heading,
            &body,
            &gettext("Open"),
            adw::ResponseAppearance::Destructive,
            {
                let anchor = parent.downgrade();
                move || {
                    if let Some(anchor) = anchor.upgrade() {
                        launch_file(&anchor, &path);
                    }
                }
            },
        )
        .present(Some(&parent));
    });
}

// Another app can follow links in the file.
fn links_refused(parent: &gtk::Widget, again: impl FnOnce() + 'static) -> bool {
    let limit = crate::domain::parental::Limit::Links;
    crate::support::parent_prompt::refuses(Some(parent), limit, again)
}

fn launch_file(parent: &gtk::Widget, path: &std::path::Path) {
    let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(path)));
    let parent = parent.clone();
    let window = parent.root().and_downcast::<gtk::Window>();
    launcher.launch(window.as_ref(), gio::Cancellable::NONE, move |result| {
        if let Err(error) = result {
            tracing::warn!(%error, "failed to open file in another app");
            crate::support::widgets::toast_near(
                &parent,
                &gettext("No application can open this file"),
            );
        }
    });
}

pub(super) const TILE_EDGE: i32 = 160;

/// The autoplay setting covers only the timeline. Picker GIFs animate unless the system reduces
/// motion.
pub(super) async fn picker_paintable(bytes: Vec<u8>) -> Option<gdk::Paintable> {
    picker_capped(bytes, 512).await
}

pub(super) async fn tile_paintable(bytes: Vec<u8>) -> Option<gdk::Paintable> {
    picker_capped(bytes, TILE_EDGE).await
}

async fn picker_capped(bytes: Vec<u8>, max_edge: i32) -> Option<gdk::Paintable> {
    let motion = crate::appearance::motion_allowed();
    let animated =
        crate::models::animated_paintable_from_bytes(glib::Bytes::from(&bytes), motion).await;
    match animated {
        Some(paintable) => Some(paintable),
        None => crate::models::decode_paintable_capped(bytes, max_edge).await,
    }
}

pub(crate) use crate::support::media_files::{
    write_media_copy_async, write_media_temp, write_media_temp_async,
};

#[derive(Clone, Copy)]
pub(super) enum AttachKind {
    Media,
    AnyFile,
}

impl AttachKind {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Media => crate::support::i18n::N_("Attach Photo or Video"),
            Self::AnyFile => crate::support::i18n::N_("Attach File"),
        }
    }

    pub(super) fn kinds(self) -> crate::support::files::Kinds {
        match self {
            Self::Media => crate::support::files::Kinds::new(
                &gettext("Photos & Videos"),
                &["image/*", "video/*"],
            ),
            Self::AnyFile => crate::support::files::Kinds::any(),
        }
    }
}

pub(super) fn guess_mime(path: &std::path::Path) -> String {
    use std::io::Read;

    let mut head = [0u8; 512];
    let len = std::fs::File::open(path)
        .and_then(|mut file| file.read(&mut head))
        .unwrap_or(0);
    if len == 0 {
        return "application/octet-stream".to_owned();
    }
    crate::matrix::media::mime_of(path, &head[..len])
}

#[cfg(test)]
mod tests {

    #[test]
    fn safe_extension_only_plain_names() {
        assert_eq!(crate::support::media_files::safe_extension("a.jpg"), "jpg");
        assert_eq!(
            crate::support::media_files::safe_extension("a.tar.gz"),
            "gz"
        );
        for name in ["a.jpg?x", "a.x#y", "a", "a.", "a.toolongextension12", "a.é"] {
            assert_eq!(
                crate::support::media_files::safe_extension(name),
                "bin",
                "{name}"
            );
        }
    }
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn failed_picture_shows_retry() {
        use crate::models::TimelineItemObject;
        use adw::prelude::*;

        skip_without_gtk!();
        let clamp = adw::Clamp::new();
        let picture = gtk::Picture::new();
        let retry = gtk::Button::new();
        let content = adw::ButtonContent::new();
        let play = gtk::Button::new();
        let item = glib::Object::new::<TimelineItemObject>();

        super::apply_media(&clamp, &picture, &retry, &content, &play, &item);
        assert!(!retry.get_visible(), "retry stays hidden");

        item.set_media_failed(true);
        super::apply_media(&clamp, &picture, &retry, &content, &play, &item);
        assert!(retry.get_visible(), "failed picture");
        assert!(!clamp.get_visible(), "no reserved space");
        assert!(!content.label().is_empty(), "failure label set");
    }

    #[test]
    fn hover_animates_only_when_alone() {
        assert!(super::hover_drives_animation(false, true, true));
        assert!(!super::hover_drives_animation(false, false, true));
        assert!(!super::hover_drives_animation(true, true, true));
        assert!(!super::hover_drives_animation(true, false, true));
        assert!(
            !super::hover_drives_animation(false, true, false),
            "reduced motion: no play"
        );
    }

    #[test]
    fn badge_names_next_click() {
        let (icon, tooltip) = super::animation_badge_look(false);
        assert_eq!(icon, "media-playback-start-symbolic");
        assert!(!tooltip.is_empty());
        let (icon, tooltip) = super::animation_badge_look(true);
        assert_eq!(icon, "media-playback-pause-symbolic");
        assert!(!tooltip.is_empty());
    }

    #[test]
    fn declared_size_limit_no_overflow() {
        assert_eq!(super::scaled_to(400, 4_000_000, 560, 420), (1, 420));
        assert_eq!(super::scaled_to(i32::MAX, i32::MAX, 560, 420), (420, 420));
        assert_eq!(super::scaled_to(i32::MAX, 1, 560, 420), (560, 1));
    }

    #[test]
    fn scaled_to_caps_keeps_aspect() {
        assert_eq!(super::scaled_to(120, 80, 560, 420), (120, 80));
        assert_eq!(super::scaled_to(1120, 560, 560, 420), (560, 280));
        assert_eq!(super::scaled_to(1920, 1080, 560, 420), (560, 315));
        assert_eq!(super::scaled_to(300, 900, 560, 420), (140, 420));
        let (w, h) = super::scaled_to(0, 0, 560, 420);
        assert!(w >= 1 && h >= 1);
        assert_eq!(super::scaled_to(10_000, 1, 560, 420), (560, 1));
    }

    #[test]
    fn cap_follows_themes_image_box() {
        assert_eq!(super::scaled_to(1920, 1080, 420, 340), (420, 236));
        assert_eq!(super::scaled_to(1920, 1080, 400, 320), (400, 225));
        let metrics = crate::appearance::metrics();
        assert!(metrics.image_max_w > 0 && metrics.image_max_h > 0);
        assert!(metrics.sticker_max_w > 0 && metrics.sticker_max_h > 0);
        assert!(metrics.sticker_max_w < metrics.image_max_w);
        assert!(metrics.sticker_max_h < metrics.image_max_h);
        let (w, h) = super::scaled_to(1206, 1502, metrics.image_max_w, metrics.image_max_h);
        assert!(w <= metrics.image_max_w && h <= metrics.image_max_h);
    }

    #[test]
    fn sticker_capped_to_smaller_box() {
        let metrics = crate::appearance::metrics();
        let (photo_w, photo_h) = super::scaled_dimensions(1024, 512, false);
        let (sticker_w, sticker_h) = super::scaled_dimensions(1024, 512, true);
        assert!(sticker_w < photo_w && sticker_h < photo_h);
        assert!(sticker_w <= metrics.sticker_max_w && sticker_h <= metrics.sticker_max_h);
        assert_eq!(sticker_w, sticker_h * 2);
        assert_eq!(super::scaled_dimensions(64, 64, true), (64, 64));
    }

    #[test]
    fn copies_get_own_files() {
        let first = crate::support::media_files::write_media_copy("clip.mp4", b"same bytes")
            .expect("write");
        let second = crate::support::media_files::write_media_copy("clip.mp4", b"same bytes")
            .expect("write");
        assert_ne!(first, second);
        std::fs::remove_file(&first).expect("remove");
        assert!(second.exists());
        std::fs::remove_file(&second).ok();
    }

    #[test]
    fn media_temp_owner_only_cache() {
        let _dirs = crate::test_support::isolate_user_dirs();
        let path = super::write_media_temp("clip.mp4", b"decrypted bytes").expect("write");

        // Decrypted media is written only to the 0700 private cache, as an owner-only file.
        let media_dir = crate::support::paths::private_cache_dir("media").expect("cache dir");
        assert!(path.starts_with(&media_dir));
        assert_eq!(path.extension().and_then(|ext| ext.to_str()), Some("mp4"));
        let mode = std::fs::metadata(&path)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn guess_mime_sniffs_content_first() {
        let dir = std::env::temp_dir().join(format!("breve-mime-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("misnamed.png");
        std::fs::write(&path, b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\n").expect("write");

        assert_eq!(super::guess_mime(&path), "application/pdf");

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn guess_mime_uses_plain_name() {
        let dir = std::env::temp_dir().join(format!("breve-mime-name-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("notes.txt");
        std::fs::write(&path, b"just some text").expect("write");

        assert_eq!(super::guess_mime(&path), "text/plain");

        std::fs::remove_dir_all(&dir).ok();
    }
}
