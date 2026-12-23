use crate::settings::ColorScheme;

pub(crate) fn scheme(stored: ColorScheme) -> adw::ColorScheme {
    match stored {
        ColorScheme::Light => adw::ColorScheme::ForceLight,
        ColorScheme::Dark => adw::ColorScheme::ForceDark,
        ColorScheme::System => adw::ColorScheme::Default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chosen_scheme_overrides_system() {
        assert_eq!(scheme(ColorScheme::Light), adw::ColorScheme::ForceLight);
        assert_eq!(scheme(ColorScheme::Dark), adw::ColorScheme::ForceDark);
    }

    // A stored string that no Breve build writes also follows the system.
    #[test]
    fn system_and_unknown_map_to_default() {
        use crate::settings::StoredChoice as _;
        assert_eq!(scheme(ColorScheme::System), adw::ColorScheme::Default);
        for stored in ["system", "", "sepia"] {
            let choice = ColorScheme::parse(stored).unwrap_or_default();
            assert_eq!(scheme(choice), adw::ColorScheme::Default, "{stored}");
        }
    }
}
