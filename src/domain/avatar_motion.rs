use crate::domain::mime_type;

/// The paintable keeps the encoded bytes to rebuild a released animation.
pub(crate) const MAX_ANIMATED_AVATAR_BYTES: usize = 2 * 1024 * 1024;

/// 25 s at the 20 ms minimum frame time.
pub(crate) const MAX_AVATAR_FRAMES: usize = 1_250;

/// Every frame at full canvas size, 4 bytes per pixel. The WebP loader keeps all of them.
pub(crate) const MAX_AVATAR_FRAME_BYTES: u64 = 16 * 1024 * 1024;

pub(crate) fn timeline_plays(autoplay: bool, motion_allowed: bool) -> bool {
    autoplay && motion_allowed
}

pub(crate) fn animates(motion_allowed: bool, low_performance: bool, setting: bool) -> bool {
    motion_allowed && !low_performance && setting
}

pub(crate) fn animation_fits(encoded: usize, width: u32, height: u32, frames: usize) -> bool {
    let decoded = u64::from(width)
        .saturating_mul(u64::from(height))
        .saturating_mul(4)
        .saturating_mul(u64::try_from(frames).unwrap_or(u64::MAX));
    (1..=MAX_ANIMATED_AVATAR_BYTES).contains(&encoded)
        && (2..=MAX_AVATAR_FRAMES).contains(&frames)
        && width > 0
        && height > 0
        && decoded <= MAX_AVATAR_FRAME_BYTES
}

pub(crate) const MAX_LOG_FRAMES: usize = 5_000;

/// The loader keeps every frame that played.
pub(crate) const MAX_LOG_ANIMATION_BYTES: u64 = 512 * 1024 * 1024;

pub(crate) fn log_animation_fits(width: u32, height: u32, frames: usize) -> bool {
    let decoded = u64::from(width)
        .saturating_mul(u64::from(height))
        .saturating_mul(4)
        .saturating_mul(u64::try_from(frames).unwrap_or(u64::MAX));
    width > 0 && height > 0 && frames <= MAX_LOG_FRAMES && decoded <= MAX_LOG_ANIMATION_BYTES
}

/// Some servers return a still thumbnail of an animated image.
pub(crate) fn wants_whole_file(mimetype: Option<&str>, size: Option<u64>) -> bool {
    let animated_type = mime_type::is_gif(mimetype) || mime_type::is(mimetype, "image/webp");
    let cap = u64::try_from(MAX_ANIMATED_AVATAR_BYTES).unwrap_or(u64::MAX);
    animated_type && size.is_some_and(|size| size <= cap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_timeline_animation_shows_still() {
        assert!(log_animation_fits(500, 500, 400));
        assert!(!log_animation_fits(1224, 1224, 700));
        assert!(!log_animation_fits(10, 10, MAX_LOG_FRAMES + 1));
        assert!(!log_animation_fits(0, 10, 2));
    }

    #[test]
    fn each_input_alone_stops_it() {
        for mask in 0..8_u8 {
            let bit = |n: u8| mask & (1 << n) != 0;
            let expected = bit(0) && !bit(1) && bit(2);
            assert_eq!(animates(bit(0), bit(1), bit(2)), expected, "{mask:03b}");
        }
    }

    #[test]
    fn reduced_motion_stops_timeline_picture() {
        assert!(super::timeline_plays(true, true));
        assert!(!super::timeline_plays(true, false));
        assert!(!super::timeline_plays(false, true));
    }

    #[test]
    fn animation_fits_within_limits() {
        const BYTES: usize = MAX_ANIMATED_AVATAR_BYTES;
        for (bytes, width, height, frames, fits) in [
            (40_000, 64, 64, 30, true),
            (BYTES, 64, 64, 2, true),
            (BYTES + 1, 64, 64, 2, false),
            (1_000, 8, 8, MAX_AVATAR_FRAMES, true),
            (1_000, 8, 8, MAX_AVATAR_FRAMES + 1, false),
            // 512 x 512 at 4 bytes is 1 MiB a frame: 16 frames fit, 17 do not.
            (100_000, 512, 512, 16, true),
            (100_000, 512, 512, 17, false),
            (100_000, 4_096, 4_096, 2, false),
            (1_000, 64, 64, 1, false),
            (1_000, 64, 64, 0, false),
            (1_000, 0, 64, 4, false),
            (0, 64, 64, 4, false),
            (1_000, u32::MAX, u32::MAX, usize::MAX, false),
        ] {
            let case = format!("{bytes} bytes, {width} x {height}, {frames} frames");
            assert_eq!(animation_fits(bytes, width, height, frames), fits, "{case}");
        }
    }

    #[test]
    fn small_gif_webp_fetched_whole() {
        let cap = u64::try_from(MAX_ANIMATED_AVATAR_BYTES).expect("fits");
        for (mime, size, whole) in [
            (Some("image/gif"), Some(300_000), true),
            (Some(" image/GIF; x=y"), Some(300_000), true),
            (Some("image/webp "), Some(300_000), true),
            (Some("image/webp"), Some(300_000), true),
            (Some("IMAGE/GIF"), Some(1), true),
            (Some("image/png"), Some(300_000), false),
            (Some("image/jpeg"), Some(300_000), false),
            (None, Some(300_000), false),
            (Some("image/gif"), Some(cap), true),
            (Some("image/gif"), Some(cap + 1), false),
            (Some("image/gif"), None, false),
        ] {
            assert_eq!(wants_whole_file(mime, size), whole, "{mime:?} {size:?}");
        }
    }
}
