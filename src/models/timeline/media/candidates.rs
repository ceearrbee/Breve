use super::super::*;

pub(super) struct Thumbnail {
    pub(super) source: MediaSource,
    pub(super) size: Option<(u32, u32)>,
}

impl Thumbnail {
    pub(super) fn of(
        source: Option<MediaSource>,
        info: Option<&matrix_sdk::ruma::events::room::ThumbnailInfo>,
    ) -> Option<Self> {
        let size = info.and_then(|info| {
            Some((
                u32::try_from(info.width?).ok()?,
                u32::try_from(info.height?).ok()?,
            ))
        });
        Some(Self {
            source: source?,
            size,
        })
    }

    fn covers(&self, want: (u32, u32)) -> bool {
        self.size
            .is_some_and(|(width, height)| width >= want.0 || height >= want.1)
    }
}

// Set by the UI at startup so this layer doesn't read the theme.
static IMAGE_BOX: std::sync::OnceLock<fn() -> (u32, u32)> = std::sync::OnceLock::new();

pub(crate) const DEFAULT_IMAGE_BOX: (u32, u32) = (420, 340);

pub(crate) fn set_image_box_source(source: fn() -> (u32, u32)) {
    IMAGE_BOX.set(source).ok();
}

pub(super) fn image_box() -> (u32, u32) {
    IMAGE_BOX.get().map_or(DEFAULT_IMAGE_BOX, |source| source())
}

pub(super) fn display_scale() -> u32 {
    use gtk::prelude::*;
    let Some(display) = gdk::Display::default() else {
        return 1;
    };
    let monitors = display.monitors();
    crate::support::list_model::items::<gdk::Monitor>(&monitors)
        .map(|monitor| u32::try_from(monitor.scale_factor()).unwrap_or(1))
        .max()
        .unwrap_or(1)
        .clamp(1, 3)
}

/// An encrypted image has no thumbnail endpoint and downloads its file, so a declared thumbnail
/// that is sharp at scale 1 is enough.
pub(super) fn media_candidates(
    source: MediaSource,
    thumbnail: Option<Thumbnail>,
    is_gif: bool,
    image_box: (u32, u32),
    scale: u32,
) -> Vec<MediaRequestParameters> {
    use matrix_sdk::media::MediaThumbnailSettings;
    use matrix_sdk::ruma::api::client::media::get_content_thumbnail::v3::Method;

    let want = (image_box.0 * scale, image_box.1 * scale);
    let thumbnail = thumbnail.filter(|_| !is_gif);
    let sharp = match &source {
        MediaSource::Plain(_) => want,
        MediaSource::Encrypted(_) => image_box,
    };
    let (first, fallback) = match thumbnail {
        Some(thumb) if thumb.covers(sharp) => (Some(thumb.source), None),
        Some(thumb) => (None, Some(thumb.source)),
        None => (None, None),
    };
    let mut requests = Vec::with_capacity(2);
    if let Some(source) = first {
        requests.push(MediaRequestParameters {
            source,
            format: MediaFormat::File,
        });
    }
    let format = if is_gif {
        MediaFormat::File
    } else {
        match &source {
            MediaSource::Plain(_) => MediaFormat::Thumbnail(MediaThumbnailSettings::with_method(
                Method::Scale,
                UInt::from(want.0.max(800)),
                UInt::from(want.1.max(600)),
            )),
            MediaSource::Encrypted(_) => MediaFormat::File,
        }
    };
    requests.push(MediaRequestParameters { source, format });
    if let Some(source) = fallback {
        requests.push(MediaRequestParameters {
            source,
            format: MediaFormat::File,
        });
    }
    requests
}
