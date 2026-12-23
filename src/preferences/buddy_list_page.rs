use adw::prelude::*;
use gettextrs::gettext;

use super::page_previews::{fill, holder};
use crate::settings;
use crate::support::i18n::N_;
use crate::support::widgets::connect_key_row;

const MARKS: [(&str, &str, settings::Key<bool>); 10] = [
    (
        N_("Recent activity tint"),
        N_("Tint conversations with a message in the last six hours, fading with age"),
        settings::ROSTER_RECENCY_TINT,
    ),
    (
        N_("New message line"),
        N_("A line on the row's edge for five minutes after a message"),
        settings::ROSTER_FRESH_EDGE,
    ),
    (
        N_("Space color dot"),
        N_("A dot in the space's color after the picture"),
        settings::ROSTER_SPACE_DOT,
    ),
    (
        N_("Space name"),
        N_("The name of the room's space after the room name"),
        settings::ROSTER_SPACE_NAME,
    ),
    (
        N_("Space colors in the icon column"),
        N_("A ring in each space's color around its icon"),
        settings::SPACE_RAIL_COLOURS,
    ),
    (
        N_("Open in a window"),
        N_("A line on the edge of a conversation open in its own window"),
        settings::ROSTER_OPEN_WINDOW_EDGE,
    ),
    (
        N_("Typing"),
        N_("Three dots while someone is typing"),
        settings::ROSTER_TYPING_DOTS,
    ),
    (
        N_("Calls"),
        N_("A phone or headset icon during a call"),
        settings::ROSTER_CALL_MARK,
    ),
    (
        N_("Encryption"),
        N_("A lock if the conversation is encrypted, or an open lock if it isn't"),
        settings::ROSTER_LOCK_MARK,
    ),
    (
        N_("Unread counts"),
        N_("The number of unread messages in the badge. Off, the badge is a dot."),
        settings::ROSTER_UNREAD_COUNT,
    ),
];

fn marks_group() -> (adw::PreferencesGroup, Vec<adw::SwitchRow>) {
    let group = adw::PreferencesGroup::builder()
        .title(gettext("Buddy list marks"))
        .build();
    let rows: Vec<adw::SwitchRow> = MARKS
        .iter()
        .map(|(title, subtitle, key)| {
            let row = adw::SwitchRow::builder()
                .title(gettext(*title))
                .subtitle(gettext(*subtitle))
                .build();
            connect_key_row(&row, *key);
            group.add(&row);
            row
        })
        .collect();
    for (title, on) in [
        (gettext("Turn All Off"), false),
        (gettext("Turn All On"), true),
    ] {
        let button = adw::ButtonRow::builder().title(title).build();
        let rows = rows.clone();
        button.connect_activated(move |_| {
            for row in &rows {
                row.set_active(on);
            }
        });
        group.add(&button);
    }
    (group, rows)
}

impl super::imp::Preferences {
    pub(super) fn build_buddy_list_page(&self) {
        let preview = adw::PreferencesGroup::new();
        let sample = holder(&preview);
        fill(&sample, &crate::shell::samples::marks());
        self.buddy_list_page.add(&preview);
        self.buddy_list_page.add(&self.list_group());
        let (marks, rows) = marks_group();
        for row in rows {
            let sample = sample.downgrade();
            row.connect_active_notify(move |_| {
                if let Some(sample) = sample.upgrade() {
                    fill(&sample, &crate::shell::samples::marks());
                }
            });
        }
        self.buddy_list_page.add(&marks);
    }

    // `layout_page.rs` connects these rows, as a layout sets some of them.
    fn list_group(&self) -> adw::PreferencesGroup {
        self.roster_layout_row.set_title(&gettext("Group by"));
        self.roster_layout_row
            .set_model(Some(&gtk::StringList::new(&[
                &gettext("Type"),
                &gettext("None"),
                &gettext("Space"),
            ])));
        self.spaces_reorder_row.set_title(&gettext("Edit spaces"));
        self.spaces_reorder_row
            .set_subtitle(&gettext("Drag and pin spaces in the sidebar"));
        self.roster_on_right_row
            .set_title(&gettext("Buddy list on the right"));
        self.icon_strip_on_right_row
            .set_title(&gettext("Icon column on the right of the list"));
        self.auto_scale_row
            .set_title(&gettext("Show names only in narrow windows"));
        let group = adw::PreferencesGroup::builder()
            .title(gettext("Buddy list"))
            .build();
        group.add(&self.roster_layout_row);
        for row in [
            &self.spaces_reorder_row,
            &self.roster_on_right_row,
            &self.icon_strip_on_right_row,
            &self.auto_scale_row,
        ] {
            group.add(row);
        }
        group
    }
}

#[cfg(test)]
mod tests {
    use adw::subclass::prelude::ObjectSubclassIsExt;

    use super::*;

    #[gtk::test]
    fn mark_rows_follow_their_keys() {
        if !crate::test_support::use_build_schema() {
            return;
        }
        skip_without_gtk!();
        let names: std::collections::HashSet<_> = MARKS.iter().map(|mark| mark.2.name).collect();
        assert_eq!(names.len(), MARKS.len(), "one key per row");
        let (_, rows) = marks_group();
        for (row, (_, _, key)) in rows.iter().zip(MARKS) {
            let start = key.get();
            assert_eq!(row.is_active(), start, "{} at start", key.name);
            row.set_active(!start);
            assert_eq!(key.get(), !start, "{} follows its row", key.name);
        }
    }

    #[gtk::test]
    fn all_marks_turn_off_and_on() {
        if !crate::test_support::use_build_schema() {
            return;
        }
        skip_without_gtk!();
        let (group, _rows) = marks_group();
        let press = |title: &str| {
            let list = crate::support::widgets::descendant::<gtk::ListBox>(group.upcast_ref())
                .expect("the rows");
            let mut child = list.first_child();
            while let Some(row) = child {
                child = row.next_sibling();
                if let Some(button) = row.downcast_ref::<adw::ButtonRow>() {
                    if button.title() == title {
                        button.emit_by_name::<()>("activated", &[]);
                        return;
                    }
                }
            }
            panic!("no {title}");
        };
        press("Turn All Off");
        assert!(MARKS.iter().all(|(_, _, key)| !key.get()));
        press("Turn All On");
        assert!(MARKS.iter().all(|(_, _, key)| key.get()));
    }

    #[gtk::test]
    fn page_order_and_live_preview() {
        if !crate::test_support::use_build_schema() {
            return;
        }
        skip_without_gtk!();
        let prefs = crate::preferences::Preferences::default();
        let page = &prefs.imp().buddy_list_page;
        let title = |index| page.group(index).map(|group| group.title());
        assert_eq!(title(1).as_deref(), Some("Buddy list"));
        assert_eq!(title(2).as_deref(), Some("Buddy list marks"));
        let count = |mark: fn(&crate::roster::row::RoomRow) -> bool| {
            let mut shown = 0;
            let mut stack = vec![page.group(0).expect("a preview").upcast::<gtk::Widget>()];
            while let Some(widget) = stack.pop() {
                if let Some(row) = widget.downcast_ref::<crate::roster::row::RoomRow>() {
                    shown += u32::from(mark(row));
                }
                let mut child = widget.first_child();
                while let Some(next) = child {
                    child = next.next_sibling();
                    stack.push(next);
                }
            }
            shown
        };
        // The typing store forgets a typist after 30 seconds.
        crate::models::typing::store().clear();
        assert_eq!(count(|row| row.imp().typing_dots.get_visible()), 1);
        let locks = || count(|row| row.imp().lock_mark.get_visible());
        assert_eq!(locks(), 0);
        let marks = page.group(2).expect("the marks");
        let list = crate::support::widgets::descendant::<gtk::ListBox>(marks.upcast_ref())
            .expect("the rows");
        let index = MARKS
            .iter()
            .position(|mark| mark.2.name == settings::ROSTER_LOCK_MARK.name)
            .and_then(|index| i32::try_from(index).ok())
            .expect("the lock mark");
        list.row_at_index(index)
            .and_downcast::<adw::SwitchRow>()
            .expect("its switch")
            .set_active(true);
        assert_eq!(locks(), 2);
    }
}
