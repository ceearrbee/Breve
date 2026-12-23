use gettextrs::gettext;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;

use matrix_sdk::ruma::events::StateEventType;

use crate::matrix::power::{ADMIN, MODERATOR};

/// `level` is `None` when the store has no level.
pub(super) fn who_can_change(level: Option<i64>) -> String {
    match level {
        Some(ADMIN) => gettext("An admin can change these settings."),
        Some(MODERATOR) => gettext("A moderator can change these settings."),
        Some(level) => gettext("Members with level {n} or higher can change these settings.")
            .replace("{n}", &level.to_string()),
        None => gettext("Members with a higher level can change these settings."),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Load {
    Pending,
    Failed(String),
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Shown {
    Spinner,
    Failure(String),
    ReadOnly,
    Nothing,
}

pub(super) fn shown(load: &Load, can_change: bool) -> Shown {
    match load {
        Load::Pending => Shown::Spinner,
        Load::Failed(reason) => Shown::Failure(reason.clone()),
        Load::Done if can_change => Shown::Nothing,
        Load::Done => Shown::ReadOnly,
    }
}

pub(super) fn rows_show(load: &Load) -> bool {
    *load == Load::Done
}

#[derive(Debug, Clone)]
pub(super) struct Head {
    group: adw::PreferencesGroup,
    holder: gtk::Box,
    required: Rc<Cell<Option<i64>>>,
    line: Rc<RefCell<Option<gtk::Label>>>,
}

impl Head {
    pub(super) fn new(page: &adw::PreferencesPage) -> Self {
        let group = adw::PreferencesGroup::new();
        page.insert(&group, 0);
        Self::in_group(&group)
    }

    pub(super) fn in_group(group: &adw::PreferencesGroup) -> Self {
        let holder = gtk::Box::new(gtk::Orientation::Vertical, 12);
        group.add(&holder);
        let group = group.clone();
        let head = Self {
            group,
            holder,
            required: Rc::default(),
            line: Rc::default(),
        };
        head.show(&Shown::Spinner, || {});
        head
    }

    pub(super) fn set(&self, load: &Load, can_change: bool, retry: impl Fn() + 'static) {
        self.show(&shown(load, can_change), retry);
    }

    pub(super) fn set_required(&self, level: Option<i64>) {
        self.required.set(level);
        if let Some(line) = self.line.borrow().as_ref() {
            line.set_label(&who_can_change(level));
        }
    }

    fn show(&self, shown: &Shown, retry: impl Fn() + 'static) {
        self.line.replace(None);
        crate::support::widgets::empty_box(&self.holder);
        self.group.set_visible(*shown != Shown::Nothing);
        match shown {
            Shown::Spinner => {
                let spinner = adw::Spinner::builder()
                    .width_request(32)
                    .height_request(32)
                    .halign(gtk::Align::Center)
                    .margin_top(24)
                    .margin_bottom(24)
                    .build();
                crate::support::widgets::name_control(
                    &spinner,
                    &gettext("Getting the room settings"),
                );
                self.holder.append(&spinner);
            }
            Shown::Failure(reason) => self.failure(reason, retry),
            Shown::ReadOnly => {
                let line = gtk::Label::builder()
                    .label(who_can_change(self.required.get()))
                    .xalign(0.0)
                    .wrap(true)
                    .css_classes(["dimmed"])
                    .build();
                self.holder.append(&line);
                self.line.replace(Some(line));
            }
            Shown::Nothing => {}
        }
    }

    fn failure(&self, reason: &str, retry: impl Fn() + 'static) {
        let title = gtk::Label::builder()
            .label(gettext("Couldn't Load the Room Settings"))
            .wrap(true)
            .css_classes(["heading"])
            .build();
        let why = gtk::Label::builder()
            .label(reason)
            .wrap(true)
            .selectable(true)
            .css_classes(["dimmed"])
            .build();
        let again = gtk::Button::builder()
            .label(gettext("Try Again"))
            .halign(gtk::Align::Center)
            .css_classes(["pill"])
            .build();
        again.connect_clicked(move |_| retry());
        self.holder.append(&title);
        self.holder.append(&why);
        self.holder.append(&again);
    }

    #[cfg(test)]
    pub(super) fn line_text(&self) -> Option<String> {
        self.line
            .borrow()
            .as_ref()
            .map(|line| line.label().to_string())
    }

    /// Reads the group's own flag, as `is_visible` also depends on the parent window, which tests
    /// don't show.
    #[cfg(test)]
    pub(super) fn is_shown(&self) -> bool {
        self.group.get_visible()
    }
}

pub(super) const ROOM_TYPES: [StateEventType; 3] = [
    StateEventType::RoomName,
    StateEventType::RoomTopic,
    StateEventType::RoomAvatar,
];

const ACCESS_TYPES: [StateEventType; 6] = [
    StateEventType::RoomEncryption,
    StateEventType::RoomJoinRules,
    StateEventType::RoomHistoryVisibility,
    StateEventType::RoomGuestAccess,
    StateEventType::RoomCanonicalAlias,
    StateEventType::RoomServerAcl,
];

pub(super) fn access_types(encrypted: Option<bool>) -> &'static [StateEventType] {
    if encrypted == Some(false) {
        &ACCESS_TYPES
    } else {
        &ACCESS_TYPES[1..]
    }
}

impl super::RoomSettingsWindow {
    pub(super) fn load_required(
        &self,
        room: &matrix_sdk::Room,
        types: &'static [StateEventType],
        head: fn(&super::imp::RoomSettingsWindow) -> Option<&Head>,
    ) {
        use gtk::subclass::prelude::ObjectSubclassIsExt as _;
        let room = room.clone();
        crate::support::widgets::on_tokio_ok(
            self,
            async move { crate::matrix::power::view::required_level(&room, types).await },
            move |window, level| {
                if let Some(head) = head(window.imp()) {
                    head.set_required(level);
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loading_page_spins_without_rows() {
        assert_eq!(shown(&Load::Pending, true), Shown::Spinner);
        assert_eq!(shown(&Load::Pending, false), Shown::Spinner);
        assert!(!rows_show(&Load::Pending));
    }

    #[test]
    fn failure_reports_reason_hides_rows() {
        let load = Load::Failed("M_FORBIDDEN".to_owned());
        assert_eq!(shown(&load, true), Shown::Failure("M_FORBIDDEN".to_owned()));
        assert_eq!(
            shown(&load, false),
            Shown::Failure("M_FORBIDDEN".to_owned())
        );
        assert!(!rows_show(&load));
    }

    #[test]
    fn read_only_page_has_line() {
        assert_eq!(shown(&Load::Done, true), Shown::Nothing);
        assert_eq!(shown(&Load::Done, false), Shown::ReadOnly);
        assert!(rows_show(&Load::Done));
    }

    #[test]
    fn head_hidden_when_empty() {
        skip_without_gtk!();
        let page = adw::PreferencesPage::new();
        let head = Head::new(&page);
        assert!(head.is_shown(), "a new page loads");
        head.set(&Load::Done, true, || {});
        assert!(!head.is_shown());
        head.set(&Load::Failed("no answer".to_owned()), true, || {});
        assert!(head.is_shown());
        head.set(&Load::Done, false, || {});
        assert!(head.is_shown(), "read-only page: line");
        head.set_required(Some(100));
        assert_eq!(
            head.line_text().as_deref(),
            Some("An admin can change these settings.")
        );
        head.set(&Load::Done, true, || {});
        assert_eq!(head.line_text(), None);
    }

    #[test]
    fn encryption_not_in_access_level() {
        use matrix_sdk::ruma::events::room::power_levels::RoomPowerLevelsEventContent;
        use matrix_sdk::ruma::int;
        use matrix_sdk::ruma::room_version_rules::AuthorizationRules;
        let mut content = RoomPowerLevelsEventContent::new(&AuthorizationRules::V11);
        content.state_default = int!(100);
        content
            .events
            .insert(StateEventType::RoomEncryption.into(), int!(50));
        let levels = crate::test_support::levels_of(content);
        let level = |encrypted| {
            crate::matrix::power::view::level_to_change(&levels, access_types(encrypted))
        };
        assert_eq!(level(Some(true)), Some(100));
        assert_eq!(
            who_can_change(level(Some(true))),
            "An admin can change these settings."
        );
        assert_eq!(level(Some(false)), Some(50), "can enable encryption");
        assert_eq!(level(None), Some(100), "unknown state");
    }

    #[test]
    fn read_only_line_names_level() {
        assert_eq!(
            who_can_change(Some(100)),
            "An admin can change these settings."
        );
        assert_eq!(
            who_can_change(Some(50)),
            "A moderator can change these settings."
        );
        assert_eq!(
            who_can_change(Some(75)),
            "Members with level 75 or higher can change these settings."
        );
        assert_eq!(
            who_can_change(None),
            "Members with a higher level can change these settings."
        );
    }
}
