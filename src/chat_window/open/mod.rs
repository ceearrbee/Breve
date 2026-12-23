use super::*;

// A thread tab isn't its room's tab, but a room tab that shows a thread answers for that thread.
fn tab_serves(tab: &RoomTab, room_id: &str, thread_root: Option<&str>) -> bool {
    tab.room_id() == room_id
        && match thread_root {
            None => tab.is_room_view(),
            Some(root) => tab.thread_root().as_deref() == Some(root),
        }
}

pub(crate) fn record_entry(tab: &RoomTab) -> String {
    crate::application::encode_tab(
        &tab.room_id(),
        tab.thread_root().as_deref(),
        tab.view_number(),
    )
}

/// Searches `windows` in order, and the application lists the focused window first.
pub(crate) fn room_tab_anywhere(
    windows: &[gtk::Window],
    room_id: &str,
    thread_root: Option<&str>,
) -> Option<(gtk::Window, RoomTab)> {
    tab_anywhere(windows, |tab| tab_serves(tab, room_id, thread_root))
}

/// A replay finds a view of a room by its record `entry`, never by the room ID alone.
pub(crate) fn entry_tab_anywhere(
    windows: &[gtk::Window],
    entry: &str,
) -> Option<(gtk::Window, RoomTab)> {
    tab_anywhere(windows, |tab| record_entry(tab) == entry)
}

fn tab_anywhere(
    windows: &[gtk::Window],
    serves: impl Fn(&RoomTab) -> bool,
) -> Option<(gtk::Window, RoomTab)> {
    windows.iter().find_map(|window| {
        room_tabs_of(window)
            .into_iter()
            .find(&serves)
            .map(|tab| (window.clone(), tab))
    })
}

pub(crate) fn select_tab_in(view: &adw::TabView, tab: &RoomTab) -> bool {
    let Some(page) = page_of(view, tab) else {
        return false;
    };
    select_page(view, &page);
    true
}

fn select_page(view: &adw::TabView, page: &adw::TabPage) {
    crate::support::generation::select_for_open(|| view.set_selected_page(page));
    if let Ok(tab) = page.child().downcast::<RoomTab>() {
        tab.focus_composer_when_ready();
    }
}

pub(crate) fn raise_tab(window: &gtk::Window, tab: &RoomTab) {
    if let Some(main) = window.downcast_ref::<crate::window::MatrixClientWindow>() {
        main.raise_docked(tab);
    } else {
        for view in tab_views_of(window) {
            if select_tab_in(&view, tab) {
                break;
            }
        }
    }
    window.present();
}

/// Returns whether a tab answered, so the caller must not add a second one.
pub(crate) fn raise_held(
    windows: &[gtk::Window],
    room_id: &str,
    thread_root: Option<&str>,
    raise: Raise,
) -> bool {
    let Some((window, tab)) = room_tab_anywhere(windows, room_id, thread_root) else {
        return false;
    };
    if raise == Raise::Now {
        raise_tab(&window, &tab);
    }
    true
}

pub(crate) fn free_view(windows: &[gtk::Window], room_id: &str) -> u32 {
    let used: std::collections::HashSet<u32> = windows
        .iter()
        .flat_map(room_tabs_of)
        .filter(|tab| tab.room_id() == room_id)
        .map(|tab| tab.view_number())
        .collect();
    (1..u32::MAX).find(|view| !used.contains(view)).unwrap_or(1)
}

fn windows_of(widget: &impl IsA<gtk::Widget>) -> Vec<gtk::Window> {
    widget
        .as_ref()
        .root()
        .and_downcast::<gtk::Window>()
        .and_then(|window| window.application())
        .map(|app| app.windows())
        .unwrap_or_default()
}

pub(crate) fn open_another_view_beside(tab: &RoomTab) {
    let Some(room) = tab.room_object() else {
        return;
    };
    let Some(window) = tab.root().and_downcast::<gtk::Window>() else {
        return;
    };
    crate::support::generation::start_open();
    let Some((view, page)) = tab_views_of(&window).into_iter().find_map(|view| {
        let page = page_of(&view, tab)?;
        Some((view, page))
    }) else {
        return;
    };
    let number = free_view(&windows_of(tab), &room.room_id());
    let after = view.page_position(&page) + 1;
    add_view_at(&view, &room, None, number, Some(after), Raise::Now);
}

pub(crate) fn add_view_in(
    view: &adw::TabView,
    room: &RoomObject,
    thread: Option<matrix_sdk::ruma::OwnedEventId>,
    number: u32,
    raise: Raise,
) {
    add_view_at(view, room, thread, number, None, raise);
}

fn add_view_at(
    view: &adw::TabView,
    room: &RoomObject,
    thread: Option<matrix_sdk::ruma::OwnedEventId>,
    number: u32,
    position: Option<i32>,
    raise: Raise,
) {
    // A pinned tab keeps its place at the start of the strip.
    let position = position.map(|position| position.max(view.n_pinned_pages()));
    let page = append_tab(view, room, thread, number, position);
    if raise == Raise::Now {
        select_page(view, &page);
    }
}

fn insert_tab(view: &adw::TabView, tab: &RoomTab, position: Option<i32>) -> adw::TabPage {
    crate::support::generation::select_for_open(|| match position {
        Some(position) => view.insert(tab, position),
        None => view.append(tab),
    })
}

pub(crate) fn add_or_focus_in(view: &adw::TabView, room: &RoomObject, raise: Raise) {
    focus_or_add(view, room, None, raise);
}

pub(crate) fn open_thread_in(
    view: &adw::TabView,
    room: &RoomObject,
    thread: matrix_sdk::ruma::OwnedEventId,
    raise: Raise,
) {
    focus_or_add(view, room, Some(thread), raise);
}

// A thread tab holds the same room but isn't the room tab.
fn focus_or_add(
    view: &adw::TabView,
    room: &RoomObject,
    thread: Option<matrix_sdk::ruma::OwnedEventId>,
    raise: Raise,
) {
    let room_id = room.room_id();
    let held = room_pages(view)
        .find(|(_, tab)| tab_serves(tab, &room_id, thread.as_ref().map(|root| root.as_str())));
    if let Some((page, _)) = held {
        if raise == Raise::Now {
            select_page(view, &page);
        }
        return;
    }
    add_view_in(view, room, thread, 0, raise);
}

fn append_tab(
    view: &adw::TabView,
    room: &RoomObject,
    thread: Option<matrix_sdk::ruma::OwnedEventId>,
    number: u32,
    position: Option<i32>,
) -> adw::TabPage {
    let tab = match thread {
        Some(thread) => RoomTab::new_thread(room, thread),
        None => RoomTab::new(room),
    };
    // Set this before the insert. The insert records the open tabs.
    tab.imp().view.set(number);
    let page = insert_tab(view, &tab, position);
    connect_badges(&page, &tab, room);
    page
}

fn connect_badges(page: &adw::TabPage, tab: &RoomTab, room: &RoomObject) {
    // The parent index resolves later, so this is a binding. The overview search matches this
    // keyword.
    room.bind_property("parent-space-name", page, "keyword")
        .sync_create()
        .build();
    update_tab_badge(page, room);
    tab_icon::bind_tab_icon(page, room, tab.upcast_ref(), |handler| {
        tab.hold_badge_handler(handler);
    });
    // The `RoomObject` lives as long as the buddy list, so the tab disconnects its handler on
    // close.
    let badge_handler =
        room.connect_unread_count_notify(weak!(page, move |room| update_tab_badge(&page, room)));
    tab.hold_badge_handler(badge_handler);
    for property in ["is-muted", "has-mention", "display-name"] {
        tab.hold_badge_handler(room.connect_notify_local(
            Some(property),
            weak!(page, move |room, _| update_tab_badge(&page, room)),
        ));
    }
}

pub(crate) fn open_thread_window(
    app: &impl IsA<gtk::Application>,
    room: &RoomObject,
    root_id: matrix_sdk::ruma::OwnedEventId,
) {
    if raise_held(
        &app.windows(),
        &room.room_id(),
        Some(root_id.as_str()),
        Raise::Now,
    ) {
        return;
    }
    let window = ChatWindow::new(app);
    open_thread_in(&window.imp().tab_view, room, root_id, Raise::Now);
    window.present();
}

pub(crate) fn open_room_window(app: &impl IsA<gtk::Application>, room: &RoomObject) {
    let wanted = room.room_id();
    let open = app.windows().iter().find_map(|other| {
        tab_views_of(other).into_iter().find_map(|view| {
            let (page, _) = room_pages(&view).find(|(_, tab)| tab_serves(tab, &wanted, None))?;
            Some((view, page))
        })
    });
    let window = ChatWindow::new(app);
    match open {
        Some((view, page)) => crate::support::generation::select_for_open(|| {
            view.transfer_page(&page, &window.imp().tab_view, 0);
        }),
        None => window.add_or_focus(room, Raise::Now),
    }
    window.present();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Attempt {
    Done,
    Pending,
    Missing,
}

fn timeline_tab(windows: &[gtk::Window], room_id: &str) -> Option<RoomTab> {
    let (_, tab) = room_tab_anywhere(windows, room_id, None)?;
    tab.show_room_timeline();
    Some(tab)
}

/// Returns `false` while no tab of the room exists. A jump asks once, which leaves a thread
/// opened later open.
pub(crate) fn show_room_in_tab(windows: &[gtk::Window], room_id: &str) -> bool {
    timeline_tab(windows, room_id).is_some()
}

/// Leaves what the tab shows alone. The caller sets that once with [`show_room_in_tab`].
pub(crate) fn jump_in_room_tab(windows: &[gtk::Window], room_id: &str, event_id: &str) -> Attempt {
    match room_tab_anywhere(windows, room_id, None) {
        None => Attempt::Missing,
        Some((_, tab)) if tab.jump_to_event(event_id) => Attempt::Done,
        Some(_) => Attempt::Pending,
    }
}

pub(crate) fn thread_in_room_tab(
    windows: &[gtk::Window],
    room: &str,
    thread: &str,
    event_id: Option<&str>,
) -> Attempt {
    let Ok(thread_root) = matrix_sdk::ruma::OwnedEventId::try_from(thread) else {
        return Attempt::Done;
    };
    match room_tab_anywhere(windows, room, None) {
        None => Attempt::Missing,
        Some((_, tab)) => {
            match event_id {
                Some(event_id) => tab.open_thread_panel_at(thread_root, event_id),
                None => tab.open_thread_panel(thread_root),
            }
            Attempt::Done
        }
    }
}

pub(crate) fn quote_in_room_tab(
    windows: &[gtk::Window],
    room_id: &str,
    sender: &str,
    body: &str,
) -> Attempt {
    match timeline_tab(windows, room_id) {
        None => Attempt::Missing,
        Some(tab) => {
            tab.quote(sender, body);
            Attempt::Done
        }
    }
}

#[cfg(test)]
mod tests;
