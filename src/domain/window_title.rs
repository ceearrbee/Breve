pub(crate) fn counted_title(base: &str, count: u32) -> String {
    match super::unread::badge(count) {
        Some(badge) => format!("{base} ({badge})"),
        None => base.to_owned(),
    }
}

/// `unread` counts conversations.
pub(crate) fn window_title(room: Option<&str>, unread: u32) -> String {
    let app = crate::profile::shown_name();
    match room.map(str::trim).filter(|name| !name.is_empty()) {
        Some(name) => format!("{name} — {app}"),
        None => counted_title(&app, unread),
    }
}

#[cfg(test)]
mod tests {
    use super::{counted_title, window_title};

    #[test]
    fn tab_title_appends_unread_count() {
        assert_eq!(counted_title("Room", 0), "Room");
        assert_eq!(counted_title("Room", 3), "Room (3)");
        assert_eq!(counted_title("Room", 99), "Room (99)");
        assert_eq!(counted_title("Room", 250), "Room (99+)");
    }

    #[test]
    fn title_names_conversation_or_unread() {
        for (conversation, unread, title) in [
            (Some("Rust"), 4, "Rust — Breve"),
            (Some("Thread · Rust"), 0, "Thread · Rust — Breve"),
            (None, 0, "Breve"),
            (None, 3, "Breve (3)"),
            (None, 120, "Breve (99+)"),
            (Some(""), 2, "Breve (2)"),
            (Some("  "), 0, "Breve"),
        ] {
            assert_eq!(
                window_title(conversation, unread),
                title,
                "{conversation:?}"
            );
        }
    }
}
