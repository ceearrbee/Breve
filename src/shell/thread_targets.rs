use adw::prelude::*;
use gettextrs::gettext;
use gtk::gio;

const GROUP: &str = "thread";

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum ThreadOpenTarget {
    Window,
    MainChat,
    Panel,
}

impl ThreadOpenTarget {
    pub(crate) const ALL: [Self; 3] = [Self::Window, Self::MainChat, Self::Panel];

    const fn action(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::MainChat => "main-chat",
            Self::Panel => "panel",
        }
    }

    fn label(self) -> String {
        match self {
            Self::Window => gettext("Open in New Window"),
            Self::MainChat => gettext("Open in Main View"),
            Self::Panel => gettext("Open in Side Panel"),
        }
    }
}

fn menu() -> gio::Menu {
    let menu = gio::Menu::new();
    for target in ThreadOpenTarget::ALL {
        menu.append(
            Some(&target.label()),
            Some(&format!("{GROUP}.{}", target.action())),
        );
    }
    menu
}

/// Call once per row, and call [`detach`] when the row is recycled.
pub(crate) fn attach(row: &impl IsA<gtk::Widget>, chosen: impl Fn(ThreadOpenTarget) + 'static) {
    let widget = row.as_ref().clone();
    let chosen = std::rc::Rc::new(chosen);
    let actions = gio::SimpleActionGroup::new();
    for target in ThreadOpenTarget::ALL {
        let action = gio::SimpleAction::new(target.action(), None);
        let chosen = std::rc::Rc::clone(&chosen);
        action.connect_activate(move |_, _| chosen(target));
        actions.add_action(&action);
    }
    widget.insert_action_group(GROUP, Some(&actions));

    crate::support::platform::on_context_press(&widget, |widget, x, y| {
        pop_menu(widget, x, y);
    });
    crate::support::keys::on_menu_key(&widget, pop_from_keyboard);
}

pub(crate) fn pop_from_keyboard(row: &gtk::Widget) -> bool {
    let (x, y) = (f64::from(row.width()) / 2.0, f64::from(row.height()) / 2.0);
    pop_menu(row, x, y)
}

/// A popover left on a recycled row stops the list.
pub(crate) fn detach(row: &impl IsA<gtk::Widget>) {
    let row = row.as_ref();
    let mut child = row.first_child();
    while let Some(widget) = child {
        child = widget.next_sibling();
        if let Ok(popover) = widget.downcast::<gtk::Popover>() {
            popover.unparent();
        }
    }
}

pub(crate) fn app_of(widget: &impl IsA<gtk::Widget>) -> Option<gtk::Application> {
    widget
        .as_ref()
        .root()
        .and_downcast::<gtk::Window>()
        .and_then(|window| window.application())
}

pub(crate) fn take(
    app: &impl IsA<gtk::Application>,
    room: &crate::models::RoomObject,
    thread: matrix_sdk::ruma::OwnedEventId,
    target: ThreadOpenTarget,
    panel: impl FnOnce(matrix_sdk::ruma::OwnedEventId),
) {
    crate::support::generation::start_open();
    match target {
        ThreadOpenTarget::Panel => panel(thread),
        ThreadOpenTarget::Window => crate::chat_window::open_thread_window(app, room, thread),
        ThreadOpenTarget::MainChat => {
            if let Some(app) = app
                .as_ref()
                .downcast_ref::<crate::application::MatrixClientApplication>()
            {
                app.open_room_thread_raising(room, thread, crate::chat_window::Raise::Now);
            }
        }
    }
}

fn pop_menu(row: &gtk::Widget, x: f64, y: f64) -> bool {
    // A recycled row can lack a root. It keeps its old popover then.
    if row.root().is_none() {
        return false;
    }
    detach(row);
    crate::room_files::pop_menu(row, &menu(), Some((x, y)))
}

#[cfg(test)]
mod tests {
    use super::{gio, menu, ThreadOpenTarget, GROUP};
    use gtk::prelude::*;

    #[test]
    fn target_retires_pending_lookup_first() {
        skip_without_gtk!();
        let app = gtk::Application::new(None::<&str>, gio::ApplicationFlags::NON_UNIQUE);
        let room: crate::models::RoomObject = glib::Object::new();
        let thread = matrix_sdk::ruma::owned_event_id!("$root:example.org");
        let before = crate::support::generation::start_open();
        let ran = std::cell::Cell::new(false);
        super::take(&app, &room, thread, ThreadOpenTarget::Panel, |_| {
            assert!(!crate::support::generation::is_latest_open(before));
            ran.set(true);
        });
        assert!(ran.get());
    }

    #[test]
    fn menu_offers_each_target_once() {
        skip_without_gtk!();
        let menu = menu();
        assert!(crate::support::menu_case::broken(&menu).is_empty());
        assert_eq!(
            menu.n_items(),
            i32::try_from(ThreadOpenTarget::ALL.len()).unwrap()
        );
        for (index, target) in ThreadOpenTarget::ALL.iter().enumerate() {
            let target = format!("{GROUP}.{}", target.action());
            let named: String = menu
                .item_attribute_value(
                    i32::try_from(index).unwrap(),
                    gio::MENU_ATTRIBUTE_ACTION,
                    Some(glib::VariantTy::STRING),
                )
                .expect("the item names an action")
                .get()
                .expect("the action is a string");
            assert_eq!(named, target);
        }
    }

    #[test]
    fn each_target_has_own_action() {
        let mut seen = std::collections::HashSet::new();
        for target in ThreadOpenTarget::ALL {
            assert!(seen.insert(target.action()), "{target:?} repeats an action");
        }
    }
}
