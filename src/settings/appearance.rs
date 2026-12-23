use glib::prelude::{FromVariant, ToVariant as _};
use gtk::prelude::SettingsExt as _;

use super::keys::{
    FONT_FAMILY, LINE_WIDTH, MESSAGE_STYLE, ROSTER_IDENTITY_COLOUR, TAB_TINY_AFTER, UI_DENSITY,
};
use super::{Density, LineWidth, MessageStyle, Settings, StoredChoice, SETTINGS};

pub(crate) fn line_width() -> LineWidth {
    cached(LINE_WIDTH, || SETTINGS.with(|s| s.choice(LINE_WIDTH)))
}

pub(crate) fn set_line_width(value: LineWidth) {
    super::forget_cached_choices();
    SETTINGS.with(|s| s.set_choice(LINE_WIDTH, value));
}

pub(crate) fn ui_density() -> Density {
    themed_choice(UI_DENSITY, |m| m.default_density)
}

pub(crate) fn set_ui_density(value: Density) {
    SETTINGS.with(|s| s.set_choice(UI_DENSITY, value));
}

pub(crate) fn font_family() -> String {
    FONT_FAMILY.get()
}

pub(crate) fn font_family_chosen() -> bool {
    SETTINGS.with(|s| s.is_user_set(FONT_FAMILY.name))
}

pub(crate) fn set_font_family(value: &str) {
    FONT_FAMILY.set(value);
}

pub(crate) fn reset_font_family() {
    SETTINGS.with(|s| s.reset(FONT_FAMILY.name));
}

pub(crate) fn message_style() -> MessageStyle {
    cached(MESSAGE_STYLE, || {
        themed_choice(MESSAGE_STYLE, |m| m.default_message_style)
    })
}

/// The cache keeps the choice for the whole run when no schema stores it, as in a test.
pub(crate) fn set_message_style(value: MessageStyle) {
    super::forget_cached_choices();
    SETTINGS.with(|s| s.set_choice(MESSAGE_STYLE, value));
    super::cache_choice(MESSAGE_STYLE, value);
}

pub(crate) fn tab_tiny_after() -> i32 {
    themed_int(TAB_TINY_AFTER, |m| m.default_tab_tiny_after)
}

pub(crate) fn set_tab_tiny_after(value: i32) {
    SETTINGS.with(|s| s.write(TAB_TINY_AFTER, &value.to_variant()));
}

pub(crate) fn roster_identity_colour() -> bool {
    themed_bool(ROSTER_IDENTITY_COLOUR, |m| m.default_roster_identity_colour)
}

pub(crate) fn set_roster_identity_colour(value: bool) {
    SETTINGS.with(|s| s.set_bool(ROSTER_IDENTITY_COLOUR, value));
}

fn cached<C: StoredChoice>(key: &'static str, read: impl FnOnce() -> C) -> C {
    if let Some(value) = super::cached_choice(key) {
        return value;
    }
    let value = read();
    super::cache_choice(key, value);
    value
}

fn resolve_themed<C: StoredChoice>(user: Option<&str>, theme_default: C) -> C {
    user.and_then(C::parse).unwrap_or(theme_default)
}

// `user_value` stays `Some` after any write, even of the default, so a chosen density survives a
// theme change.
fn themed_choice<C: StoredChoice>(
    key: &str,
    theme_default: fn(&crate::appearance::ThemeMetrics) -> C,
) -> C {
    let user = SETTINGS.with(|s| s.user::<String>(key));
    resolve_themed(
        user.as_deref(),
        theme_default(&crate::appearance::metrics()),
    )
}

fn themed_bool(
    key: &'static str,
    theme_default: fn(&crate::appearance::ThemeMetrics) -> bool,
) -> bool {
    if let Some(cached) = super::cached_bool(key) {
        return cached;
    }
    let value = SETTINGS
        .with(|s| s.user(key))
        .unwrap_or_else(|| theme_default(&crate::appearance::metrics()));
    super::cache_bool(key, value);
    value
}

fn themed_int(key: &str, theme_default: fn(&crate::appearance::ThemeMetrics) -> i32) -> i32 {
    SETTINGS
        .with(|s| s.user(key))
        .unwrap_or_else(|| theme_default(&crate::appearance::metrics()))
}

impl Settings {
    pub(super) fn user<T: FromVariant>(&self, key: &str) -> Option<T> {
        self.inner.as_ref()?.user_value(key)?.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::appearance::native_metrics;

    #[test]
    fn chosen_style_holds_for_run() {
        for style in [
            MessageStyle::Irc,
            MessageStyle::Bubbles,
            MessageStyle::Warm,
            MessageStyle::Rows,
        ] {
            set_message_style(style);
            assert_eq!(message_style(), style);
        }
    }

    #[test]
    fn theme_defaults_yield_to_choice() {
        let m = native_metrics();
        assert_eq!(resolve_themed(None, m.default_density), m.default_density);
        assert_eq!(
            resolve_themed(Some("dense"), m.default_density),
            Density::Dense
        );
        assert_eq!(
            resolve_themed(None, m.default_message_style),
            m.default_message_style
        );
        assert_eq!(
            resolve_themed(Some("bubbles"), m.default_message_style),
            MessageStyle::Bubbles
        );
    }

    #[test]
    fn unknown_choice_reads_theme_default() {
        let m = native_metrics();
        assert_eq!(
            resolve_themed(Some("roomy"), m.default_density),
            Density::Compact
        );
        assert_eq!(
            resolve_themed(Some("compact"), m.default_message_style),
            MessageStyle::Warm
        );
    }
}
