use adw::prelude::*;
use gettextrs::gettext;

use crate::settings::{row_of, value_at};

pub(super) const SKINS: [&str; 3] = ["breve", "gnome", "aero"];

pub(super) const ACCENTS: [&str; 7] = ["auto", "blue", "teal", "green", "orange", "pink", "purple"];

pub(super) fn setup_string_combo(
    row: &adw::ComboRow,
    rows: &'static [&'static str],
    current: &str,
    store: impl Fn(&'static str) + 'static,
) {
    row.set_selected(row_of(rows, &current).unwrap_or(0));
    row.connect_selected_notify(move |row| {
        if let Some(value) = value_at(rows, row.selected()) {
            store(value);
        }
    });
}

pub(super) fn setup_provider_combo(
    row: &adw::ComboRow,
    providers: &'static [crate::search::Provider],
    current: &str,
    set: fn(&str),
) {
    let model = gtk::StringList::new(&[]);
    for provider in providers {
        model.append(provider.name);
    }
    row.set_model(Some(&model));
    let selected = providers.iter().position(|p| p.id == current).unwrap_or(0);
    row.set_selected(u32::try_from(selected).unwrap_or(0));
    row.connect_selected_notify(move |row| {
        if let Some(provider) = providers.get(row.selected() as usize) {
            set(provider.id);
        }
    });
}

pub(super) const TEXT_PRESETS: [f64; 5] = [75.0, 100.0, 150.0, 200.0, 300.0];

pub(super) fn text_preset_labels() -> [String; 5] {
    [
        gettext("Smaller (75%)"),
        gettext("Default (100%)"),
        gettext("Large (150%)"),
        gettext("Larger (200%)"),
        gettext("Huge (300%)"),
    ]
}

pub(super) fn presets_within(max_percent: f64) -> usize {
    TEXT_PRESETS
        .iter()
        .take_while(|preset| **preset <= max_percent)
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_registry_skin_has_row() {
        for skin in crate::appearance::SKIN_IDS {
            assert!(SKINS.contains(skin), "{skin} has no row");
        }
        let plain: Vec<&str> = SKINS
            .iter()
            .copied()
            .filter(|skin| !crate::appearance::SKIN_IDS.contains(skin))
            .collect();
        assert_eq!(plain, [crate::appearance::PLAIN_SKIN]);
        assert_eq!(SKINS[0], "breve", "schema default");
    }

    #[test]
    fn first_accent_row_follows_system() {
        assert_eq!(ACCENTS[0], "auto");
        assert_eq!(row_of(&ACCENTS, &"#3584e4"), None, "hex has no row");
    }

    #[test]
    fn preset_past_range_hidden() {
        assert_eq!(presets_within(500.0), TEXT_PRESETS.len());
        assert_eq!(presets_within(200.0), 4);
        assert_eq!(presets_within(99.0), 1);
    }
}
