use adw::prelude::*;
use gettextrs::gettext;

use crate::domain::parental::{Hours, Limit};

fn words(limit: Limit) -> (usize, String, String) {
    match limit {
        Limit::Invites => (
            0,
            gettext("Block all invites"),
            gettext("The homeserver declines every invite to this account"),
        ),
        Limit::Joining => (
            0,
            gettext("Block joining rooms"),
            gettext("Ask for the parent password before joining a room or opening public rooms"),
        ),
        Limit::NewConversations => (
            0,
            gettext("Block new conversations"),
            gettext(
                "Ask for the parent password before starting a conversation or inviting someone",
            ),
        ),
        Limit::Bridges => (
            0,
            gettext("Hide bridges"),
            gettext("Hide the list of bridges to other networks"),
        ),
        Limit::PrivateMedia => (
            1,
            gettext("Show media only in private rooms"),
            gettext("Pictures and videos from public rooms stay hidden"),
        ),
        Limit::InvitePictures => (1, gettext("Hide pictures on invites"), String::new()),
        Limit::LinkPreviews => (1, gettext("Block link previews"), String::new()),
        Limit::GifSearch => (1, gettext("Block GIF search"), String::new()),
        Limit::WebSearch => (
            1,
            gettext("Block web search"),
            gettext("Web pages and pictures in the emoji and sticker picker"),
        ),
        Limit::AddingStickers => (
            1,
            gettext("Block adding stickers"),
            gettext("Add to Stickers stays off"),
        ),
        Limit::Links => (
            1,
            gettext("Block opening links"),
            gettext("Links show as text and can be copied, but don't open"),
        ),
        Limit::Widgets => (1, gettext("Block widgets and integrations"), String::new()),
        Limit::Location => (2, gettext("Block sharing location"), String::new()),
        Limit::StayHidden => (
            2,
            gettext("Stay hidden"),
            gettext(
                "Others see this account as offline, with no typing notice or public read receipt",
            ),
        ),
        Limit::Profile => (
            2,
            gettext("Lock profile"),
            gettext("Name, picture, time zone and status"),
        ),
        Limit::ContactDetails => (2, gettext("Lock email and phone"), String::new()),
        Limit::Account => (
            3,
            gettext("Ask for the password in account settings"),
            gettext(
                "Add Account, Sign Out, signing out devices, recovery, key import and export, \
                 and Import Settings",
            ),
        ),
    }
}

pub(super) fn limit_groups() -> (Vec<adw::PreferencesGroup>, Vec<(Limit, adw::SwitchRow)>) {
    let groups: Vec<adw::PreferencesGroup> = [
        gettext("Contact"),
        gettext("Content"),
        gettext("Personal Details"),
        gettext("Account"),
    ]
    .into_iter()
    .map(|title| adw::PreferencesGroup::builder().title(title).build())
    .collect();
    let mut switches = Vec::new();
    for limit in Limit::ALL {
        let (group, title, subtitle) = words(limit);
        let row = adw::SwitchRow::builder().title(title).active(true).build();
        if !subtitle.is_empty() {
            row.set_subtitle(&subtitle);
        }
        groups[group].add(&row);
        switches.push((limit, row));
    }
    (groups, switches)
}

pub(super) fn group(title: &str, rows: &[&gtk::Widget]) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(title).build();
    for row in rows {
        group.add(*row);
    }
    group
}

#[derive(Clone)]
pub(super) struct HoursRows {
    pub(super) row: adw::ExpanderRow,
    from: adw::ComboRow,
    until: adw::ComboRow,
}

impl HoursRows {
    pub(super) fn show(&self, hours: Option<Hours>, fallback: Hours) {
        let shown = hours.unwrap_or(fallback);
        self.row.set_enable_expansion(hours.is_some());
        self.from.set_selected(u32::from(shown.from));
        self.until.set_selected(u32::from(shown.until));
    }

    pub(super) fn hours(&self) -> Option<Hours> {
        let hour = |row: &adw::ComboRow| u8::try_from(row.selected()).ok();
        self.row.enables_expansion().then(|| Hours {
            from: hour(&self.from).unwrap_or(Hours::DEFAULT.from),
            until: hour(&self.until).unwrap_or(Hours::DEFAULT.until),
        })
    }

    pub(super) fn connect_changed(&self, changed: impl Fn() + Clone + 'static) {
        let on = changed.clone();
        self.row.connect_enable_expansion_notify(move |_| on());
        for row in [&self.from, &self.until] {
            let changed = changed.clone();
            row.connect_selected_notify(move |_| changed());
        }
    }
}

pub(super) fn every_day_rows() -> HoursRows {
    hours_rows(
        &gettext("Allowed hours"),
        &gettext("Outside these hours Breve shows no conversations and sends no notifications"),
    )
}

pub(super) fn weekend_rows() -> HoursRows {
    hours_rows(
        &gettext("Different hours on weekends"),
        &gettext("Saturday and Sunday"),
    )
}

fn until_words(from: u32, until: u32) -> String {
    match until.cmp(&from) {
        std::cmp::Ordering::Less => gettext("The next day"),
        std::cmp::Ordering::Equal => gettext("Open all day"),
        std::cmp::Ordering::Greater => String::new(),
    }
}

fn hours_rows(title: &str, subtitle: &str) -> HoursRows {
    let hours = adw::ExpanderRow::builder()
        .title(title)
        .subtitle(subtitle)
        .show_enable_switch(true)
        .expanded(true)
        .build();
    let times: Vec<String> = (0..24).map(crate::support::time::hour_label).collect();
    let times: Vec<&str> = times.iter().map(String::as_str).collect();
    let combo = |title: String| {
        let row = adw::ComboRow::builder()
            .title(title)
            .model(&gtk::StringList::new(&times))
            .build();
        hours.add_row(&row);
        row
    };
    let from = combo(gettext("From"));
    let until = combo(gettext("Until"));
    let rows = HoursRows {
        row: hours,
        from,
        until,
    };
    // Both start at 00:00, and showing 00:00 again notifies nothing, so set the subtitle here.
    rows.until.set_subtitle(&until_words(0, 0));
    for combo in [&rows.from, &rows.until] {
        let (from, until) = (rows.from.downgrade(), rows.until.downgrade());
        combo.connect_selected_notify(move |_| {
            if let (Some(from), Some(until)) = (from.upgrade(), until.upgrade()) {
                until.set_subtitle(&until_words(from.selected(), until.selected()));
            }
        });
    }
    rows
}

pub(super) fn always_group() -> adw::PreferencesGroup {
    adw::PreferencesGroup::builder()
        .title(gettext("Always Available"))
        .description(gettext(
            "Blocking a person, leaving a room, reporting a message, a person or a room, \
             and turning notifications off never need the password.",
        ))
        .build()
}

pub(super) fn allow_rows() -> (adw::ExpanderRow, adw::EntryRow) {
    let allow = adw::ExpanderRow::builder()
        .title(gettext("Allow invites only from these people and servers"))
        .subtitle(gettext("Lets these through while Block all invites is on"))
        .show_enable_switch(true)
        .expanded(true)
        .build();
    let warning = adw::ActionRow::builder()
        .title(gettext("Uses an unfinished Matrix feature"))
        .subtitle(gettext(
            "Your homeserver may ignore this list (MSC4155). Breve then declines other invites \
             itself, but only while it runs.",
        ))
        .css_classes(["warning"])
        .build();
    warning.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
    allow.add_row(&warning);
    let add = adw::EntryRow::builder()
        .title(gettext("Add a person or a server"))
        .show_apply_button(true)
        .build();
    allow.add_row(&add);
    (allow, add)
}

pub(super) fn allow_entry_row(entry: &str) -> (adw::ActionRow, gtk::Button) {
    let row = adw::ActionRow::builder().title(entry).build();
    let remove = crate::support::widgets::icon_button("user-trash-symbolic", &gettext("Remove"));
    row.add_suffix(&remove);
    (row, remove)
}

pub(crate) fn resting_page(opens_at: u8) -> adw::ToastOverlay {
    let button = |label: String| {
        gtk::Button::builder()
            .label(label)
            .halign(gtk::Align::Center)
            .css_classes(["pill"])
            .build()
    };
    let hour = button(gettext("One More Hour…"));
    hour.connect_clicked(|button| crate::support::parent_prompt::ask_hour(button.upcast_ref()));
    let settings = button(gettext("Settings"));
    settings.set_action_name(Some("app.preferences"));
    let buttons = gtk::Box::new(gtk::Orientation::Vertical, 8);
    buttons.append(&hour);
    buttons.append(&settings);
    let page = adw::StatusPage::builder()
        .icon_name("system-lock-screen-symbolic")
        .css_classes(["compact"])
        .title(gettext("Outside Allowed Hours"))
        .description(
            gettext("Breve opens again at {time}. A parent can change the hours in Settings.")
                .replace("{time}", &crate::support::time::hour_label(opens_at)),
        )
        .child(&buttons)
        .vexpand(true)
        .build();
    // Its own toast overlay, as the session's is on a hidden page.
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&page));
    toasts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_rows_read_back() {
        skip_without_gtk!();
        let rows = weekend_rows();
        let late = Hours {
            from: 10,
            until: 22,
        };
        rows.show(None, Hours::DEFAULT);
        assert_eq!(rows.hours(), None);
        rows.row.set_enable_expansion(true);
        assert_eq!(rows.hours(), Some(Hours::DEFAULT), "starts as every day");
        rows.show(Some(late), Hours::DEFAULT);
        assert_eq!(rows.hours(), Some(late));
        assert_eq!(rows.until.subtitle().as_deref(), Some(""));
        rows.from.set_selected(22);
        assert_eq!(rows.until.subtitle().as_deref(), Some("Open all day"));
        rows.from.set_selected(23);
        assert_eq!(rows.until.subtitle().as_deref(), Some("The next day"));
        let midnight = weekend_rows();
        midnight.show(Some(Hours { from: 0, until: 0 }), Hours::DEFAULT);
        assert_eq!(midnight.until.subtitle().as_deref(), Some("Open all day"));
    }

    #[test]
    fn every_limit_has_a_row() {
        skip_without_gtk!();
        let (groups, switches) = limit_groups();
        assert_eq!(groups.len(), 4);
        assert_eq!(switches.len(), Limit::ALL.len());
        assert!(switches.iter().all(|(_, row)| !row.title().is_empty()));
    }
}
