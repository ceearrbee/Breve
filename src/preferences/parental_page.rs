use std::rc::Rc;

use adw::prelude::*;
use gettextrs::gettext;

use super::parental_rows::{
    allow_entry_row, allow_rows, always_group, every_day_rows, group, limit_groups, weekend_rows,
    HoursRows,
};
use crate::domain::parental::{allow_entry, Hours, Limit, Settings};
use crate::support::parent_lock;
use crate::support::password_dialog::{
    field_list, password_row, problem_label, show_pair_problem, PairProblem,
};
use crate::support::time::hour_label;

const MIN_PASSWORD: usize = 6;

pub(super) fn check_pair(
    first: &adw::PasswordEntryRow,
    again: &adw::PasswordEntryRow,
    problem: &gtk::Label,
    ready: impl Fn(bool) + 'static,
) {
    let check = Rc::new(glib::clone!(
        #[weak]
        first,
        #[weak]
        again,
        #[weak]
        problem,
        move || {
            let why = PairProblem::of(&first.text(), &again.text(), MIN_PASSWORD);
            show_pair_problem(&problem, &first, &again, why);
            ready(why.is_none() && !again.text().is_empty());
        }
    ));
    for row in [first, again] {
        let check = Rc::clone(&check);
        row.connect_changed(move |_| check());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lock {
    Unset,
    Locked,
    Unlocked,
}

impl Lock {
    fn name(self) -> &'static str {
        match self {
            Self::Unset => "unset",
            Self::Locked => "locked",
            Self::Unlocked => "unlocked",
        }
    }

    fn now() -> Self {
        if !parent_lock::is_set() {
            Self::Unset
        } else if parent_lock::is_unlocked() {
            Self::Unlocked
        } else {
            Self::Locked
        }
    }
}

#[derive(Clone)]
pub(crate) struct Tab {
    stack: gtk::Stack,
    locked: adw::StatusPage,
    main: adw::SwitchRow,
    limits: Rc<Vec<(Limit, adw::SwitchRow)>>,
    hours: HoursRows,
    weekend: HoursRows,
    allow: adw::ExpanderRow,
    listed: Rc<std::cell::Cell<Vec<adw::ActionRow>>>,
    protection: super::parental_anchor::Protection,
    password_rows: Rc<std::cell::OnceCell<[adw::ButtonRow; 2]>>,
    // Set while `refresh` moves the rows, so their signals save nothing.
    refreshing: Rc<std::cell::Cell<bool>>,
}

impl std::fmt::Debug for Tab {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Tab")
    }
}

fn save(tab: &Tab, edit: impl Fn(&mut Settings) + 'static) {
    if tab.refreshing.get() {
        return;
    }
    let Some(mut settings) = parent_lock::current() else {
        return;
    };
    let before = settings.clone();
    edit(&mut settings);
    if settings == before {
        return;
    }
    let tab = tab.clone();
    glib::spawn_future_local(async move {
        if let Err(error) = parent_lock::update(edit).await {
            tracing::warn!(%error, "saving parental controls failed");
            crate::support::widgets::toast_near(&tab.stack, &gettext("The change wasn't saved"));
        }
        tab.refresh();
    });
}

impl Tab {
    pub(crate) fn refresh(&self) {
        let lock = Lock::now();
        self.locked.set_title(&if parent_lock::is_on() {
            gettext("Parental Controls Are On")
        } else {
            gettext("Parental Controls Are Off")
        });
        self.stack.set_visible_child_name(lock.name());
        let Some(settings) = parent_lock::current().filter(|_| lock == Lock::Unlocked) else {
            return;
        };
        let protected = parent_lock::is_protected();
        self.protection.show(protected);
        for row in self.password_rows.get().into_iter().flatten() {
            row.set_visible(!protected);
        }
        self.refreshing.set(true);
        self.show_settings(&settings);
        self.refreshing.set(false);
    }

    fn show_settings(&self, settings: &Settings) {
        self.main.set_active(settings.enabled);
        for (limit, row) in self.limits.iter() {
            row.set_active(!settings.off.contains(limit));
            row.set_sensitive(settings.enabled);
        }
        let hours = settings.hours.unwrap_or(Hours::DEFAULT);
        self.hours.show(settings.hours, hours);
        self.weekend.show(settings.weekend, hours);
        self.hours.row.set_sensitive(settings.enabled);
        self.weekend
            .row
            .set_sensitive(settings.enabled && settings.hours.is_some());
        self.allow.set_sensitive(settings.blocks(Limit::Invites));
        self.allow.set_enable_expansion(settings.allow.is_some());
        self.show_allowlist(settings.allow.as_deref().unwrap_or_default());
    }

    fn show_allowlist(&self, allow: &[String]) {
        let listed = self.listed.take();
        // Skipped when unchanged, so the timer's refresh leaves keyboard focus on a Remove button.
        if listed
            .iter()
            .map(adw::ActionRow::title)
            .eq(allow.iter().map(String::as_str))
        {
            self.listed.set(listed);
            return;
        }
        for row in listed {
            self.allow.remove(&row);
        }
        let mut rows = Vec::new();
        for entry in allow {
            let (row, remove) = allow_entry_row(entry);
            let owned = entry.clone();
            remove.connect_clicked(glib::clone!(
                #[strong(rename_to = tab)]
                self,
                move |_| {
                    let owned = owned.clone();
                    save(&tab, move |settings| {
                        if let Some(list) = settings.allow.as_mut() {
                            list.retain(|listed| *listed != owned);
                        }
                    });
                }
            ));
            self.allow.add_row(&row);
            rows.push(row);
        }
        self.listed.set(rows);
    }

    fn connect_rows(&self) {
        let tab = self.clone();
        self.main.connect_active_notify(move |row| {
            let on = row.is_active();
            save(&tab, move |settings| settings.enabled = on);
        });
        for (limit, row) in self.limits.iter() {
            let (tab, limit) = (self.clone(), *limit);
            row.connect_active_notify(move |row| {
                let on = row.is_active();
                save(&tab, move |settings| {
                    if on {
                        settings.off.remove(&limit);
                    } else {
                        settings.off.insert(limit);
                    }
                });
            });
        }
        let hours_changed = {
            let tab = self.clone();
            move || {
                let (hours, weekend) = (tab.hours.hours(), tab.weekend.hours());
                save(&tab, move |settings| {
                    settings.hours = hours;
                    settings.weekend = weekend;
                    settings.extra_until = None;
                });
            }
        };
        self.hours.connect_changed(hours_changed.clone());
        self.weekend.connect_changed(hours_changed);
        let tab = self.clone();
        self.allow.connect_enable_expansion_notify(move |row| {
            let on = row.enables_expansion();
            let entries = parent_lock::current().and_then(|settings| settings.allow);
            if !on && !tab.refreshing.get() && entries.is_some_and(|list| !list.is_empty()) {
                ask_remove_list(&tab);
                return;
            }
            save(&tab, move |settings| match (on, settings.allow.is_some()) {
                (true, false) => settings.allow = Some(Vec::new()),
                (false, true) => settings.allow = None,
                _ => {}
            });
        });
    }

    fn connect_add(&self, add: &adw::EntryRow) {
        let tab = self.clone();
        add.connect_apply(move |field| {
            let Some(entry) = allow_entry(&field.text()) else {
                crate::support::widgets::toast_near(
                    field,
                    &gettext("Enter a Matrix ID, such as @alice:example.org, or a server name"),
                );
                return;
            };
            field.set_text("");
            save(&tab, move |settings| {
                let list = settings.allow.get_or_insert_with(Vec::new);
                if !list.contains(&entry) {
                    list.push(entry.clone());
                }
            });
        });
    }
}

fn ask_remove_list(tab: &Tab) {
    let removed = tab.clone();
    let dialog = crate::support::widgets::confirm_dialog(
        &gettext("Remove the Allowed List?"),
        "",
        &gettext("Remove"),
        adw::ResponseAppearance::Destructive,
        move || save(&removed, |settings| settings.allow = None),
    );
    let kept = tab.clone();
    dialog.connect_response(Some("cancel"), move |_, _| kept.refresh());
    dialog.present(Some(&tab.stack));
}

fn unset_page(tab: &Rc<std::cell::OnceCell<Tab>>) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let first = password_row(&gettext("Parent password"));
    let again = password_row(&gettext("Repeat the password"));
    let problem = problem_label();
    // A wrapping label keeps the pill inside 360 px at large text.
    let words = gtk::Label::builder()
        .label(gettext("Set Password and Turn On"))
        .wrap(true)
        .justify(gtk::Justification::Center)
        .build();
    let set = gtk::Button::builder()
        .child(&words)
        .halign(gtk::Align::Center)
        .margin_top(12)
        .sensitive(false)
        .css_classes(["pill", "suggested-action"])
        .build();
    check_pair(
        &first,
        &again,
        &problem,
        weak!(set, move |ready| set.set_sensitive(ready)),
    );
    let tab = tab.clone();
    set.connect_clicked(glib::clone!(
        #[weak]
        first,
        #[weak]
        again,
        move |button| {
            button.set_sensitive(false);
            let password = first.text().to_string();
            first.set_text("");
            again.set_text("");
            let tab = tab.clone();
            let button = button.clone();
            glib::spawn_future_local(async move {
                match parent_lock::set_password(password).await {
                    Ok(()) => {
                        if let Some(tab) = tab.get() {
                            schedule_lock(tab);
                        }
                    }
                    Err(error) => {
                        tracing::warn!(%error, "setting the parent password failed");
                        crate::support::widgets::toast_near(
                            &button,
                            &gettext("The password wasn't saved"),
                        );
                    }
                }
                if let Some(tab) = tab.get() {
                    tab.refresh();
                }
            });
        }
    ));
    let fields = field_list(&[first.upcast_ref(), again.upcast_ref()]);
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 0);
    box_.append(&fields);
    box_.append(&problem);
    box_.append(&set);
    let intro = adw::PreferencesGroup::builder()
        .title(gettext("Set a Parent Password"))
        .description(format!(
            "{} {}",
            gettext(
                "Parental Controls limit who can reach this account and what Breve shows. \
                 Every limit starts on, and only the parent password can turn one off.",
            ),
            gettext(
                "Invites waiting now are declined, and Breve opens only from {from} to {until} \
                 until you change the hours.",
            )
            .replace("{from}", &hour_label(Hours::DEFAULT.from))
            .replace("{until}", &hour_label(Hours::DEFAULT.until)),
        ))
        .build();
    intro.add(&box_);
    page.add(&intro);
    page
}

fn locked_page(tab: &Rc<std::cell::OnceCell<Tab>>) -> (adw::PreferencesPage, adw::StatusPage) {
    let page = adw::PreferencesPage::new();
    let unlock = gtk::Button::builder()
        .label(gettext("Unlock…"))
        .halign(gtk::Align::Center)
        .css_classes(["pill", "suggested-action"])
        .build();
    let tab = tab.clone();
    unlock.connect_clicked(move |button| {
        let tab = tab.clone();
        let unlock = crate::support::parent_prompt::Unlock::Tab;
        crate::support::parent_prompt::ask_password(button.upcast_ref(), unlock, move || {
            if let Some(tab) = tab.get() {
                tab.refresh();
                schedule_lock(tab);
            }
        });
    });
    let status = adw::StatusPage::builder()
        .icon_name("system-lock-screen-symbolic")
        .description(gettext(
            "Enter the parent password to see or change the limits. If it's forgotten, \
             Help explains how to start over.",
        ))
        .child(&unlock)
        .vexpand(true)
        .build();
    let group = adw::PreferencesGroup::new();
    group.add(&status);
    page.add(&group);
    (page, status)
}

fn unlocked_row() -> (adw::ActionRow, gtk::Button) {
    let lock_now = gtk::Button::builder()
        .label(gettext("Lock Now"))
        .valign(gtk::Align::Center)
        .build();
    let row = adw::ActionRow::builder()
        .title(gettext("Unlocked"))
        .subtitle(gettext(
            "Breve doesn't ask for the password until you lock it, close Settings, \
             or 10 minutes pass",
        ))
        .activatable_widget(&lock_now)
        .build();
    row.add_suffix(&lock_now);
    (row, lock_now)
}

fn schedule_lock(tab: &Tab) {
    let tab = tab.clone();
    glib::timeout_add_seconds_local(15, move || {
        tab.refresh();
        if parent_lock::is_unlocked() {
            glib::ControlFlow::Continue
        } else {
            glib::ControlFlow::Break
        }
    });
}

fn password_group(tab: &Tab) -> adw::PreferencesGroup {
    let row = |title: String| adw::ButtonRow::builder().title(title).build();
    let change = row(gettext("Change Password…"));
    let remove = row(gettext("Remove Password and Turn Off…"));
    remove.add_css_class("destructive-action");
    change.connect_activated(|row| super::parental_dialogs::change_password(row.upcast_ref()));
    let shown = tab.clone();
    remove.connect_activated(move |row| {
        super::parental_dialogs::remove_password(row.upcast_ref(), shown.clone());
    });
    tab.password_rows
        .get_or_init(|| [change.clone(), remove.clone()]);
    group(
        &gettext("Parent Password"),
        &[change.upcast_ref(), remove.upcast_ref()],
    )
}

fn unlocked_page(
    slot: &Rc<std::cell::OnceCell<Tab>>,
    stack: &gtk::Stack,
    locked: adw::StatusPage,
) -> (adw::PreferencesPage, Tab) {
    let page = adw::PreferencesPage::new();
    let main = adw::SwitchRow::builder()
        .title(gettext("Parental Controls"))
        .subtitle(gettext("Turn off to lift every limit at once"))
        .active(true)
        .build();
    let (unlocked, lock_now) = unlocked_row();
    page.add(&group(
        &gettext("Parental Controls"),
        &[unlocked.upcast_ref(), main.upcast_ref()],
    ));
    let (groups, limits) = limit_groups();
    for limit_group in &groups {
        page.add(limit_group);
    }
    let (hours, weekend) = (every_day_rows(), weekend_rows());
    page.add(&group(
        &gettext("Time"),
        &[hours.row.upcast_ref(), weekend.row.upcast_ref()],
    ));
    page.add(&always_group());
    let (allow, add) = allow_rows();
    page.add(&group(&gettext("Allowed Invites"), &[allow.upcast_ref()]));
    let (protection_group, protection) = super::parental_anchor::Protection::group(slot);
    let tab = Tab {
        stack: stack.clone(),
        locked,
        main,
        limits: Rc::new(limits),
        hours,
        weekend,
        allow,
        listed: Rc::default(),
        protection,
        password_rows: Rc::default(),
        refreshing: Rc::default(),
    };
    page.add(&password_group(&tab));
    page.add(&protection_group);
    slot.get_or_init(|| tab.clone());
    tab.refresh();
    tab.connect_rows();
    tab.connect_add(&add);
    let shown = tab.clone();
    lock_now.connect_clicked(move |_| {
        parent_lock::lock();
        shown.refresh();
    });
    (page, tab)
}

pub(super) fn build() -> Tab {
    let stack = gtk::Stack::new();
    let slot = Rc::new(std::cell::OnceCell::new());
    stack.add_named(&unset_page(&slot), Some(Lock::Unset.name()));
    let (locked, status) = locked_page(&slot);
    stack.add_named(&locked, Some(Lock::Locked.name()));
    let (page, tab) = unlocked_page(&slot, &stack, status);
    stack.add_named(&page, Some(Lock::Unlocked.name()));
    tab.refresh();
    let shown = tab.clone();
    stack.connect_map(move |_| shown.refresh());
    tab
}

impl super::imp::Preferences {
    pub(super) fn build_parental_page(&self) {
        let tab = build();
        let page = self.stack.add_titled_with_icon(
            &tab.stack,
            Some("parental"),
            &gettext("Parental Controls"),
            "system-lock-screen-symbolic",
        );
        page.set_visible(true);
        self.parental.replace(Some(tab));
    }
}

impl super::Preferences {
    pub(super) fn lock_parental_on_close(&self) {
        self.connect_close_request(|_| {
            parent_lock::lock();
            glib::Propagation::Proceed
        });
    }

    #[cfg(test)]
    pub(crate) fn show_parental(&self, lock: Lock) {
        use adw::subclass::prelude::ObjectSubclassIsExt;
        if let Some(tab) = self.imp().parental.borrow().as_ref() {
            tab.stack.set_visible_child_name(lock.name());
        }
        self.show_page("parental");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unlocked(settings: Settings) -> Tab {
        parent_lock::hold(Some(settings));
        let tab = build();
        tab.show_settings(&parent_lock::current().expect("settings"));
        tab
    }

    #[test]
    fn list_needs_block_all_invites() {
        skip_without_gtk!();
        let tab = unlocked(Settings::default());
        assert!(tab.allow.get_sensitive());
        let mut open = Settings::default();
        open.off.insert(Limit::Invites);
        assert!(!unlocked(open).allow.get_sensitive(), "every invite passes");
        let off = unlocked(Settings {
            enabled: false,
            ..Default::default()
        });
        assert!(!off.allow.get_sensitive() && !off.hours.row.get_sensitive());
        parent_lock::hold(None);
    }

    #[test]
    fn locked_page_states_main_switch() {
        skip_without_gtk!();
        parent_lock::hold(Some(Settings {
            enabled: false,
            ..Default::default()
        }));
        assert!(parent_lock::is_set() && !parent_lock::is_on());
        let tab = build();
        assert_eq!(tab.locked.title(), "Parental Controls Are Off");
        parent_lock::hold(Some(Settings::default()));
        tab.refresh();
        assert_eq!(tab.locked.title(), "Parental Controls Are On");
        parent_lock::hold(None);
    }

    #[test]
    fn unchanged_list_keeps_rows() {
        skip_without_gtk!();
        let tab = unlocked(Settings::default());
        let list = ["@alice:example.org".to_owned()];
        tab.show_allowlist(&list);
        let first = tab.listed.take();
        tab.listed.set(first.clone());
        tab.show_allowlist(&list);
        assert_eq!(tab.listed.take(), first);
        parent_lock::hold(None);
    }

    #[test]
    fn list_removal_asks_first() {
        skip_without_gtk!();
        let tab = unlocked(Settings {
            allow: Some(vec!["@alice:example.org".to_owned()]),
            ..Default::default()
        });
        let window = adw::Window::builder().content(&tab.stack).build();
        window.present();
        tab.allow.set_enable_expansion(false);
        let dialog = window.visible_dialog().expect("a question");
        dialog
            .downcast_ref::<adw::AlertDialog>()
            .expect("an alert")
            .emit_by_name::<()>("response", &[&"cancel"]);
        let kept = parent_lock::current().and_then(|settings| settings.allow);
        assert_eq!(kept.map(|list| list.len()), Some(1));
        window.destroy();
        parent_lock::hold(None);
    }
}
