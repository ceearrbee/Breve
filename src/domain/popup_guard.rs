//! Closes autohide popovers that the compositor left open. `WSLg` doesn't always send
//! `xdg_popup.popup_done`, which leaves a menu open after an outside click or a window change.

pub(crate) const OWN_RULES: &str = "popup-own-rules";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Trigger {
    /// A press outside any popup. On a desktop, every other press already ends a menu's grab.
    PressInWindow,
    OtherWindowActive,
    /// Checked after a delay.
    AppLostFocus,
    WindowChanged,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one flag for each fact of the popover"
)]
pub(crate) struct PopupFacts {
    pub autohide: bool,
    pub own_rules: bool,
    pub shown: bool,
    pub same_window: bool,
    /// GTK clears focus when the window goes inactive and treats a popup surface's focus as its
    /// window's, which means this keeps only a menu that took focus while its window was already
    /// inactive.
    pub focus_within: bool,
    pub app_active: bool,
}

pub(crate) fn closes(trigger: Trigger, facts: PopupFacts) -> bool {
    if !facts.autohide || facts.own_rules || !facts.shown {
        return false;
    }
    match trigger {
        Trigger::PressInWindow => true,
        Trigger::OtherWindowActive => !facts.same_window,
        Trigger::WindowChanged => facts.same_window,
        Trigger::AppLostFocus => facts.same_window && !facts.app_active && !facts.focus_within,
    }
}

/// A press on the menu button closes the menu and does not reopen it.
pub(crate) fn claims_press(closed_any: bool) -> bool {
    closed_any
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPEN_MENU: PopupFacts = PopupFacts {
        autohide: true,
        own_rules: false,
        shown: true,
        same_window: true,
        focus_within: false,
        app_active: true,
    };

    #[test]
    fn menu_closes_when_user_leaves() {
        // Each case: trigger, shown, app active, focus within, closes.
        for (trigger, shown, app_active, focus_within, expected) in [
            (Trigger::PressInWindow, true, true, false, true),
            (Trigger::PressInWindow, false, true, false, false),
            // Under `WSLg` the menu's grab makes the window inactive while the user is in it.
            (Trigger::AppLostFocus, true, false, true, false),
            (Trigger::AppLostFocus, true, false, false, true),
            // Another Breve window is active.
            (Trigger::AppLostFocus, true, true, false, false),
            (Trigger::WindowChanged, true, true, true, true),
        ] {
            let menu = PopupFacts {
                shown,
                focus_within,
                app_active,
                ..OPEN_MENU
            };
            assert_eq!(closes(trigger, menu), expected, "{trigger:?} {menu:?}");
        }
    }

    #[test]
    fn press_elsewhere_closes_other_menu() {
        let other = PopupFacts {
            same_window: false,
            ..OPEN_MENU
        };
        assert!(closes(Trigger::PressInWindow, other));
        assert!(closes(Trigger::OtherWindowActive, other));
        assert!(
            !closes(Trigger::OtherWindowActive, OPEN_MENU),
            "its own window"
        );
        assert!(!closes(Trigger::WindowChanged, other));
        assert!(!closes(
            Trigger::AppLostFocus,
            PopupFacts {
                app_active: false,
                ..other
            }
        ));
    }

    #[test]
    fn own_rules_popover_never_closes() {
        let card = PopupFacts {
            own_rules: true,
            app_active: false,
            ..OPEN_MENU
        };
        for trigger in [
            Trigger::PressInWindow,
            Trigger::OtherWindowActive,
            Trigger::AppLostFocus,
            Trigger::WindowChanged,
        ] {
            assert!(!closes(trigger, card), "{trigger:?}");
        }
    }

    #[test]
    fn popover_without_grab_never_closes() {
        let list = PopupFacts {
            autohide: false,
            ..OPEN_MENU
        };
        for trigger in [
            Trigger::PressInWindow,
            Trigger::OtherWindowActive,
            Trigger::AppLostFocus,
            Trigger::WindowChanged,
        ] {
            assert!(
                !closes(
                    trigger,
                    PopupFacts {
                        app_active: false,
                        ..list
                    }
                ),
                "{trigger:?}"
            );
        }
    }

    #[test]
    fn only_closing_press_is_claimed() {
        assert!(claims_press(true));
        assert!(!claims_press(false));
    }
}
