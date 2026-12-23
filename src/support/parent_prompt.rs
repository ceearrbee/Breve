use gettextrs::gettext;
use std::cell::Cell;
use std::time::Duration;

use adw::prelude::*;

use crate::domain::parental::Limit;
use crate::support::parent_lock;

thread_local! {
    // Set while an action the parent just allowed runs. Work it starts for later asks again.
    static PASS: Cell<bool> = const { Cell::new(false) };
}

fn with_pass(action: impl FnOnce()) {
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            PASS.set(false);
        }
    }
    PASS.set(true);
    let _clear = Clear;
    action();
}

fn parent_allows() -> bool {
    PASS.get() || parent_lock::is_unlocked()
}

pub(crate) fn refuses(
    widget: Option<&gtk::Widget>,
    limit: Limit,
    again: impl FnOnce() + 'static,
) -> bool {
    let refused = parent_lock::blocks(limit) && !parent_allows();
    if refused {
        offer_unlock(widget, again);
    }
    refused
}

pub(crate) fn when_allowed(
    widget: &gtk::Widget,
    limit: Limit,
    action: impl FnOnce() + 'static,
) -> bool {
    let refused = parent_lock::blocks(limit) && !parent_allows();
    if refused {
        offer_unlock(Some(widget), action);
    } else {
        action();
    }
    !refused
}

pub(crate) fn refusal_text() -> String {
    gettext("Turned off by a parent")
}

fn offer_unlock(widget: Option<&gtk::Widget>, action: impl FnOnce() + 'static) {
    let toast = crate::support::widgets::plain_toast(&refusal_text());
    toast.set_button_label(Some(&gettext("Unlock…")));
    let anchor = widget.map(gtk::prelude::ObjectExt::downgrade);
    let action = Cell::new(Some(action));
    toast.connect_button_clicked(move |_| {
        let anchor =
            crate::support::toast::toast_target(anchor.as_ref().and_then(glib::WeakRef::upgrade))
                .or_else(|| crate::support::toast::shown_window().map(Cast::upcast));
        if let (Some(anchor), Some(action)) = (anchor, action.take()) {
            ask_password(&anchor, Unlock::Once, action);
        }
    });
    crate::support::toast::add_near_or_active(widget.cloned(), toast);
}

pub(crate) fn guard(widget: &gtk::Widget, again: impl FnOnce() + 'static) -> bool {
    let asks = asks();
    if asks {
        ask_password(widget, Unlock::Once, again);
    }
    asks
}

pub(crate) fn asks() -> bool {
    parent_lock::blocks(Limit::Account) && !parent_allows()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unlock {
    Once,
    Tab,
    Hour,
}

impl Unlock {
    fn words(self) -> String {
        match self {
            Self::Once => gettext("Allows this one action. The limit stays on."),
            Self::Tab => gettext("Opens the limits for 10 minutes."),
            Self::Hour => gettext("Opens Breve for one hour."),
        }
    }
}

/// The prompt with this widget name stays open when the resting page closes other dialogs.
pub(crate) const PROMPT_NAME: &str = "parent-password";

pub(crate) fn ask_hour(widget: &gtk::Widget) {
    ask_password(widget, Unlock::Hour, || {});
}

pub(crate) fn ask_password(widget: &gtk::Widget, unlock: Unlock, then: impl FnOnce() + 'static) {
    prompt(widget, unlock, then, None);
}

fn prompt(
    widget: &gtk::Widget,
    unlock: Unlock,
    then: impl FnOnce() + 'static,
    problem: Option<&str>,
) {
    let anchor = widget.clone();
    let then = Cell::new(Some(then));
    let dialog = crate::support::password_dialog::password_dialog(
        &gettext("Enter the Parent Password"),
        &unlock.words(),
        &gettext("Unlock"),
        adw::ResponseAppearance::Suggested,
        move |password| {
            let anchor = anchor.clone();
            let then = then.take();
            glib::spawn_future_local(async move {
                let checked = match unlock {
                    Unlock::Once => parent_lock::check(password).await.map(|_| ()),
                    Unlock::Tab => parent_lock::unlock(password).await,
                    Unlock::Hour => parent_lock::add_hour(password).await,
                };
                let Some(then) = then else {
                    return;
                };
                match checked {
                    Ok(()) => with_pass(then),
                    Err(refusal @ parent_lock::Refusal::NotSaved) => {
                        crate::support::widgets::toast_near(&anchor, &refusal_words(refusal));
                    }
                    Err(refusal) => {
                        let anchor = crate::support::toast::toast_target(Some(anchor))
                            .or_else(|| crate::support::toast::shown_window().map(Cast::upcast));
                        if let Some(anchor) = anchor {
                            prompt(&anchor, unlock, then, Some(&refusal_words(refusal)));
                        }
                    }
                }
            });
        },
    );
    if let Some(problem) = problem {
        crate::support::password_dialog::show_problem(&dialog, problem);
    }
    dialog.set_widget_name(PROMPT_NAME);
    dialog.present(Some(widget));
}

fn refusal_words(refusal: parent_lock::Refusal) -> String {
    match refusal {
        parent_lock::Refusal::Wrong => gettext("The password is incorrect."),
        parent_lock::Refusal::Wait(left) => wait_words(left),
        parent_lock::Refusal::NotSaved => gettext("The change wasn't saved"),
    }
}

fn wait_words(left: Duration) -> String {
    let seconds = left.as_secs().max(1);
    gettextrs::ngettext(
        "Too many wrong tries. Try again in {count} second.",
        "Too many wrong tries. Try again in {count} seconds.",
        u32::try_from(seconds).unwrap_or(u32::MAX),
    )
    .replace("{count}", &seconds.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_in_asks_while_locked() {
        parent_lock::hold(None);
        assert!(!asks(), "no controls, no password");
        parent_lock::hold(Some(crate::domain::parental::Settings::default()));
        parent_lock::lock();
        assert!(asks());
        let mut open = crate::domain::parental::Settings::default();
        open.off.insert(Limit::Account);
        parent_lock::hold(Some(open));
        assert!(!asks(), "the Account limit is off");
        parent_lock::hold(None);
    }

    #[test]
    fn wrong_password_asks_again() {
        skip_without_gtk!();
        parent_lock::hold(Some(crate::domain::parental::Settings::default()));
        parent_lock::lock();
        let window = adw::Window::new();
        window.present();
        let ran = std::rc::Rc::new(Cell::new(false));
        let seen = ran.clone();
        ask_password(window.upcast_ref(), Unlock::Once, move || seen.set(true));
        let shown = || {
            window
                .visible_dialog()
                .and_downcast::<adw::AlertDialog>()
                .filter(|dialog| dialog.widget_name() == PROMPT_NAME)
        };
        let answer = |password: &str| {
            let dialog = shown().expect("a prompt");
            let child = dialog.extra_child().expect("fields");
            crate::support::widgets::descendant::<adw::PasswordEntryRow>(&child)
                .expect("a password field")
                .set_text(password);
            dialog.emit_by_name::<()>("response", &[&"confirm"]);
            dialog.force_close();
            dialog
        };
        let first = answer("wrong");
        assert!(
            crate::test_support::pump_until(|| shown().is_some_and(|dialog| dialog != first)),
            "the prompt opens again"
        );
        assert!(!ran.get());
        let child = shown()
            .and_then(|dialog| dialog.extra_child())
            .expect("fields");
        let said = crate::support::widgets::descendant::<gtk::ListBox>(&child)
            .and_then(|list| list.next_sibling())
            .and_downcast::<gtk::Label>()
            .expect("the reason");
        assert_eq!(said.label(), "The password is incorrect.");
        answer("test");
        assert!(crate::test_support::pump_until(|| ran.get()), "same action");
        window.destroy();
        parent_lock::hold(None);
    }

    #[test]
    fn pass_ends_with_action() {
        parent_lock::hold(Some(crate::domain::parental::Settings::default()));
        parent_lock::lock();
        let seen = std::rc::Rc::new(Cell::new(None));
        let inside = seen.clone();
        with_pass(move || inside.set(Some(asks())));
        assert_eq!(seen.get(), Some(false), "the action runs");
        assert!(asks(), "the next one asks");
        assert!(!parent_lock::is_unlocked(), "the tab stays locked");
        parent_lock::hold(None);
    }
}
