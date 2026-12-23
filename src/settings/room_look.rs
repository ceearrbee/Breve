use super::*;

pub(crate) fn room_text_scale(room_id: &str) -> Option<f64> {
    SETTINGS.with(|s| s.room_map::<f64>(ROOM_TEXT_SCALE).get(room_id).copied())
}

pub(crate) fn room_skin(room_id: &str) -> Option<String> {
    SETTINGS
        .with(|s| s.room_dict_entry(ROOM_SKIN.0, room_id))
        .and_then(|stored| crate::appearance::canonical_room_skin(&stored).map(str::to_owned))
}

pub(crate) fn skin() -> String {
    crate::appearance::canonical_skin(&SKIN.get()).to_owned()
}

pub(crate) fn room_bot_bans() -> std::collections::BTreeMap<String, String> {
    SETTINGS.with(|s| s.room_dict(ROOM_BOT_BAN.0))
}

/// On by default: a background image without a veil can make the text hard to read.
pub(crate) fn room_background_veil(room_id: &str) -> bool {
    SETTINGS.with(|s| s.room_dict_entry(ROOM_BACKGROUND_VEIL, room_id)) != Some("off".to_owned())
}

pub(crate) fn set_room_background_veil(room_id: &str, veil: bool) {
    let value = if veil { "on" } else { "off" };
    SETTINGS.with(|s| s.set_room_dict_entry(ROOM_BACKGROUND_VEIL, room_id, Some(value)));
}

pub(crate) fn room_backgrounds() -> Vec<(String, String, String, bool)> {
    SETTINGS.with(|s| {
        let fits = s.room_dict(ROOM_BACKGROUND_FIT.0);
        let veils = s.room_dict(ROOM_BACKGROUND_VEIL);
        s.room_dict(ROOM_BACKGROUND.0)
            .into_iter()
            .map(|(room, path)| {
                let fit = fits.get(&room).cloned().unwrap_or_default();
                let veil = veils.get(&room).map(String::as_str) != Some("off");
                (room, path, fit, veil)
            })
            .collect()
    })
}

pub(crate) fn set_room_text_scale(room_id: &str, value: Option<f64>) {
    SETTINGS.with(|s| s.set_room_entry(ROOM_TEXT_SCALE, room_id, value));
}

pub(crate) fn chosen_shortcuts() -> std::collections::BTreeMap<String, String> {
    SETTINGS.with(|s| s.room_dict(KEYBOARD_SHORTCUTS))
}

/// `Some("")` turns the action's key off, and `None` restores the default.
pub(crate) fn set_chosen_shortcut(action: &str, key: Option<&str>) {
    SETTINGS.with(|s| s.set_room_dict_entry(KEYBOARD_SHORTCUTS, action, key));
}

pub(crate) fn reset_shortcuts() {
    for action in chosen_shortcuts().into_keys() {
        set_chosen_shortcut(&action, None);
    }
}
