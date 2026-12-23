use gettextrs::gettext;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;

use crate::domain::parental::Limit;

type Rule = Rc<dyn Fn(&gtk::Widget)>;

thread_local! {
    static BOUND: RefCell<Vec<(glib::WeakRef<gtk::Widget>, Rule)>> = const { RefCell::new(Vec::new()) };
    static LISTENING: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn shown() -> bool {
    crate::settings::ADVANCED_OPTIONS.get() && !crate::support::parent_lock::is_on()
}

pub(crate) fn bind(widget: &impl IsA<gtk::Widget>) {
    bind_when(widget, || true);
}

pub(crate) fn bind_when(widget: &impl IsA<gtk::Widget>, also: impl Fn() -> bool + 'static) {
    track(widget, move || shown() && also());
}

pub(crate) fn switch_row(holder: &impl IsA<gtk::Widget>) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder()
        .title(gettext("Show advanced options"))
        .subtitle(gettext(
            "Server rules, View Source, the room ID, homeserver details, Export and Import Settings, and other settings for people who know Matrix well",
        ))
        .build();
    crate::support::widgets::connect_key_row(&row, crate::settings::ADVANCED_OPTIONS);
    track(holder, || !crate::support::parent_lock::is_on());
    row
}

pub(crate) fn hide_blocked_launchers(root: &impl IsA<gtk::Widget>) {
    if let Some(button) = root.dynamic_cast_ref::<gtk::Button>() {
        if let Some(limit) = button.action_name().as_deref().and_then(launcher_limit) {
            hide_while_blocked(button, limit);
        }
    }
    let mut child = root.as_ref().first_child();
    while let Some(widget) = child {
        hide_blocked_launchers(&widget);
        child = widget.next_sibling();
    }
}

pub(crate) fn launcher_limit(action: &str) -> Option<Limit> {
    match action {
        "app.new-dm" | "app.new-room" => Some(Limit::NewConversations),
        "app.join-room" => Some(Limit::Joining),
        _ => None,
    }
}

pub(crate) fn hide_while_blocked(widget: &impl IsA<gtk::Widget>, limit: Limit) {
    track(widget, move || !crate::support::parent_lock::blocks(limit));
}

pub(crate) fn track(widget: &impl IsA<gtk::Widget>, visible: impl Fn() -> bool + 'static) {
    follow(widget, move |widget| widget.set_visible(visible()));
}

pub(crate) fn lock_while_blocked(row: &impl IsA<adw::ActionRow>, limit: Limit) {
    let own = row.as_ref().subtitle();
    follow(row.as_ref(), move |row| {
        let blocked = crate::support::parent_lock::blocks(limit);
        row.set_sensitive(!blocked);
        if blocked {
            row.set_subtitle(&gettext("Set by a parent"));
        } else {
            row.set_subtitle(own.as_deref().unwrap_or_default());
        }
    });
}

pub(crate) fn follow<W: IsA<gtk::Widget>>(widget: &W, rule: impl Fn(&W) + 'static) {
    listen();
    rule(widget);
    let rule: Rule = Rc::new(move |widget| {
        if let Some(widget) = widget.downcast_ref() {
            rule(widget);
        }
    });
    BOUND.with_borrow_mut(|bound| {
        bound.retain(|(widget, _)| widget.upgrade().is_some());
        bound.push((widget.upcast_ref::<gtk::Widget>().downgrade(), rule));
    });
}

pub(crate) fn refresh() {
    // Collected first: a rule may read state that binds another row.
    let live: Vec<(gtk::Widget, Rule)> = BOUND.with_borrow_mut(|bound| {
        bound.retain(|(widget, _)| widget.upgrade().is_some());
        bound
            .iter()
            .filter_map(|(widget, rule)| Some((widget.upgrade()?, Rc::clone(rule))))
            .collect()
    });
    for (widget, rule) in live {
        rule(&widget);
    }
}

fn listen() {
    const KEYS: &[&str] = &[crate::settings::ADVANCED_OPTIONS.name];
    if LISTENING.replace(true) {
        return;
    }
    crate::settings::connect_changed("advanced options", KEYS, |_| refresh());
    crate::support::parent_lock::connect_changed(refresh);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_and_lock_hide_row() {
        if !crate::test_support::use_build_schema() {
            return;
        }
        let _dirs = crate::test_support::isolate_user_dirs();
        skip_without_gtk!();
        crate::support::parent_lock::hold(None);
        crate::settings::ADVANCED_OPTIONS.set(false);
        let row = adw::ActionRow::new();
        let gated = adw::ActionRow::new();
        thread_local!(static OPEN: Cell<bool> = const { Cell::new(false) });
        bind(&row);
        bind_when(&gated, || OPEN.get());
        assert!(!row.get_visible(), "off by default");

        crate::settings::ADVANCED_OPTIONS.set(true);
        assert!(crate::test_support::pump_until(|| row.get_visible()));
        assert!(!gated.get_visible(), "own rule hides it");
        OPEN.set(true);
        refresh();
        assert!(gated.get_visible());

        crate::support::parent_lock::hold(Some(crate::domain::parental::Settings::default()));
        refresh();
        assert!(!row.get_visible(), "Parental Controls hides it");
        crate::support::parent_lock::hold(Some(crate::domain::parental::Settings {
            enabled: false,
            ..Default::default()
        }));
        refresh();
        assert!(row.get_visible(), "main switch off");
        crate::support::parent_lock::hold(None);
        crate::settings::ADVANCED_OPTIONS.set(false);
    }

    #[test]
    fn blocked_launchers_hide() {
        if !crate::test_support::use_build_schema() {
            return;
        }
        skip_without_gtk!();
        crate::support::parent_lock::hold(None);
        let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let [start, join, other] =
            ["app.new-dm", "app.join-room", "app.preferences"].map(|action| {
                let button = gtk::Button::builder().action_name(action).build();
                page.append(&button);
                button
            });
        hide_blocked_launchers(&page);
        assert!(start.get_visible() && join.get_visible());

        let mut settings = crate::domain::parental::Settings::default();
        settings.off.insert(Limit::Joining);
        crate::support::parent_lock::hold(Some(settings));
        refresh();
        assert!(!start.get_visible());
        assert!(join.get_visible(), "its limit is off");
        assert!(other.get_visible());
        crate::support::parent_lock::hold(None);
        refresh();
        assert!(start.get_visible());
    }

    #[test]
    fn overridden_row_names_parent() {
        skip_without_gtk!();
        crate::support::parent_lock::hold(None);
        let row = adw::SwitchRow::builder().subtitle("Its own").build();
        lock_while_blocked(&row, Limit::StayHidden);
        assert!(row.get_sensitive());
        crate::support::parent_lock::hold(Some(crate::domain::parental::Settings::default()));
        refresh();
        assert!(!row.get_sensitive());
        assert_eq!(row.subtitle().as_deref(), Some("Set by a parent"));
        crate::support::parent_lock::hold(None);
        refresh();
        assert!(row.get_sensitive());
        assert_eq!(row.subtitle().as_deref(), Some("Its own"));
    }

    #[test]
    fn dropped_widget_leaves_list() {
        skip_without_gtk!();
        bind(&adw::ActionRow::new());
        refresh();
        assert!(
            BOUND.with_borrow(|bound| bound.iter().all(|(widget, _)| widget.upgrade().is_some()))
        );
    }
}
