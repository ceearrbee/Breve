use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use gtk::gio;
use gtk::prelude::*;
use matrix_sdk::Room;
use matrix_sdk_ui::eyeball_im::VectorDiff;

use std::collections::HashMap;

use super::reduce::reduce_update;
use super::{RoomObject, ThreadObject};
use crate::support::list_model::items;

mod among;
pub(crate) mod dropped;
pub(super) mod standalone;
mod unread;
pub(crate) use unread::{counted_unread, total_of as unread_total_of};

// Room IDs of the selected space. `None` for the "All" view.
type CurrentSpace = Rc<RefCell<Option<HashSet<String>>>>;

type SearchTerm = Rc<RefCell<String>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SortMode {
    Activity,
    Name,
}

impl SortMode {
    pub(crate) fn as_key(self) -> &'static str {
        match self {
            Self::Activity => "activity",
            Self::Name => "name",
        }
    }

    pub(crate) fn from_key(key: &str) -> Self {
        match key {
            "name" => Self::Name,
            _ => Self::Activity,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ViewMode {
    All,
    Dms,
    Favourites,
    Unread,
    Mentions,
}

type CurrentView = Rc<RefCell<ViewMode>>;

#[derive(Debug, Clone)]
pub(crate) struct Roster {
    store: gio::ListStore,
    sorted: gtk::SortListModel,
    pub(crate) invites: gtk::FilterListModel,
    pub(crate) plain_invites: gtk::FilterListModel,
    pub(crate) suspect_invites: gtk::FilterListModel,
    pub(crate) spaces: gtk::FilterListModel,
    pub(crate) favourites: gtk::FilterListModel,
    pub(crate) low_priority: gtk::FilterListModel,
    pub(crate) server_notices: gtk::FilterListModel,
    pub(crate) direct: gtk::FilterListModel,
    pub(crate) rooms: gtk::FilterListModel,
    /// The icon strip and the search box must not filter the Home sets.
    pub(crate) home_direct: gtk::FilterListModel,
    pub(crate) home_rooms: gtk::FilterListModel,
    pub(crate) home_unread: gtk::FilterListModel,
    pub(crate) unified: gtk::FilterListModel,
    pub(crate) open: gtk::FilterListModel,
    // `set_open_state` reruns `open_filter`, as `is-open` doesn't change the backing store.
    open_filter: gtk::CustomFilter,
    space_filter: gtk::CustomFilter,
    current_space: CurrentSpace,
    search_filter: gtk::CustomFilter,
    search_term: SearchTerm,
    view_filter: gtk::CustomFilter,
    current_view: CurrentView,
    threads: Rc<RefCell<HashMap<String, gio::ListStore>>>,
    parent_index: Rc<RefCell<HashMap<String, (String, String)>>>,
}

impl Default for Roster {
    fn default() -> Self {
        Self::new()
    }
}

impl Roster {
    pub(crate) fn new() -> Self {
        let store = gio::ListStore::new::<RoomObject>();

        let sorted = gtk::SortListModel::new(
            Some(dropped::without_dropped(&store)),
            Some(sorter_for(SortMode::Activity)),
        );

        let invites_filter = gtk::BoolFilter::new(Some(property_expr("is-invite")));
        let invites = gtk::FilterListModel::new(Some(sorted.clone()), Some(invites_filter));
        let split = |suspect| {
            gtk::FilterListModel::new(
                Some(invites.clone()),
                Some(crate::models::invite_risk::split_filter(suspect)),
            )
        };
        let (plain_invites, suspect_invites) = (split(false), split(true));

        let is_space = gtk::BoolFilter::new(Some(property_expr("is-space")));
        let spaces = gtk::FilterListModel::new(Some(sorted.clone()), Some(is_space));

        let (current_space, space_filter) = build_space_filter();

        let (search_term, search_filter) = build_search_filter();

        let (current_view, view_filter) = build_view_filter();

        let section = |filter: gtk::EveryFilter| {
            gtk::FilterListModel::new(Some(sorted.clone()), Some(filter))
        };
        let tag = |prop| tag_section_filter(prop, &space_filter, &search_filter, &view_filter);
        let kind = |direct| section_filter(direct, &space_filter, &search_filter, &view_filter);
        let favourites = section(tag("is-favourite"));
        let low_priority = section(tag("is-low-priority"));
        let server_notices = section(tag("is-server-notice"));
        let direct = section(kind(true));
        let rooms = section(kind(false));
        let unified = section(unified_filter(&space_filter, &search_filter, &view_filter));

        let (home_direct, home_rooms, home_unread) = home_models(&sorted);

        // The open list ignores the space, search and quick filters. None may hide an open room.
        let open_filter = gtk::CustomFilter::new(|item| {
            item.downcast_ref::<RoomObject>()
                .is_some_and(|room| room.is_open() && !room.is_invite() && !room.is_space())
        });
        let open = gtk::FilterListModel::new(Some(sorted.clone()), Some(open_filter.clone()));

        Self {
            store,
            sorted,
            invites,
            plain_invites,
            suspect_invites,
            spaces,
            favourites,
            low_priority,
            server_notices,
            direct,
            rooms,
            home_direct,
            home_rooms,
            home_unread,
            unified,
            open,
            open_filter,
            space_filter,
            current_space,
            search_filter,
            search_term,
            view_filter,
            current_view,
            threads: Rc::new(RefCell::new(HashMap::new())),
            parent_index: Rc::new(RefCell::new(HashMap::new())),
        }
    }

    pub(crate) fn thread_stores(&self) -> Rc<RefCell<HashMap<String, gio::ListStore>>> {
        self.threads.clone()
    }

    pub(crate) fn set_room_threads(&self, room_id: &str, threads: &[ThreadObject]) {
        let store = self
            .threads
            .borrow_mut()
            .entry(room_id.to_owned())
            .or_insert_with(gio::ListStore::new::<ThreadObject>)
            .clone();
        store.splice(0, store.n_items(), threads);
        let count = u32::try_from(threads.len()).unwrap_or(u32::MAX);
        let mut rooms = items::<RoomObject>(&self.store);
        if let Some(room) = rooms.find(|room| room.room_id() == room_id) {
            room.set_thread_count(count);
        }
    }

    /// A property write doesn't fire `rooms_changed`.
    pub(crate) fn set_parent_index(&self, index: &HashMap<String, (String, String)>) -> bool {
        let mut changed = false;
        let held = items::<RoomObject>(&self.store);
        for room in held {
            changed |= standalone::write_parent(&room, index);
        }
        for room in standalone::live() {
            standalone::write_parent(&room, index);
        }
        self.parent_index.replace(index.clone());
        changed
    }

    pub(crate) fn parent_of(&self, room_id: &str) -> Option<(String, String)> {
        self.parent_index.borrow().get(room_id).cloned()
    }

    pub(crate) fn set_open_state(
        &self,
        open: &HashSet<String>,
        apart: &HashSet<String>,
        current: Option<&str>,
    ) -> bool {
        let mut open_changed = false;
        for room in items::<RoomObject>(&self.store) {
            let id = room.room_id();
            let is_open = open.contains(&id);
            let is_current = current == Some(id.as_str());
            if room.is_open() != is_open {
                room.set_is_open(is_open);
                open_changed = true;
            }
            if room.is_current() != is_current {
                room.set_is_current(is_current);
            }
            let is_apart = apart.contains(&id);
            if room.is_open_apart() != is_apart {
                room.set_is_open_apart(is_apart);
            }
        }
        if open_changed {
            self.open_filter.changed(gtk::FilterChange::Different);
        }
        open_changed
    }

    pub(crate) fn open_room_ids(&self) -> HashSet<String> {
        items::<RoomObject>(&self.store)
            .filter(RoomObject::is_open)
            .map(|room| room.room_id())
            .collect()
    }

    pub(crate) fn refresh_rooms(&self, ids: &[String]) {
        if ids.is_empty() {
            return;
        }
        for room in items::<RoomObject>(&self.store) {
            if ids.contains(&room.room_id()) {
                room.refresh();
            }
        }
    }

    pub(crate) fn reapply_contact_names(&self) {
        for room in items::<RoomObject>(&self.store) {
            if room.is_direct() {
                room.reapply_contact_name();
            }
        }
    }

    pub(crate) fn reload_avatars(&self) {
        for room in items::<RoomObject>(&self.store) {
            room.reload_avatar();
        }
    }

    pub(crate) fn set_sort_mode(&self, mode: SortMode) {
        self.sorted.set_sorter(Some(&sorter_for(mode)));
    }

    pub(crate) fn set_search(&self, term: &str) {
        self.search_term
            .replace(crate::support::casefold::key(term));
        self.search_filter.changed(gtk::FilterChange::Different);
    }

    pub(crate) fn set_space(&self, child_ids: Option<HashSet<String>>) {
        self.current_space.replace(child_ids);
        self.space_filter.changed(gtk::FilterChange::Different);
    }

    pub(crate) fn set_view(&self, mode: ViewMode) {
        self.current_view.replace(mode);
        self.view_filter.changed(gtk::FilterChange::Different);
    }

    pub(crate) fn view(&self) -> ViewMode {
        *self.current_view.borrow()
    }

    /// Direct messages are left out, as any space admin can list one in a space.
    pub(crate) fn unread_by_room(&self) -> HashMap<String, u32> {
        items::<RoomObject>(&self.store)
            .filter(|room| !room.is_invite() && !room.is_space() && !room.is_direct())
            .map(|room| (room.room_id(), unread::counted_unread(&room)))
            .filter(|(_, count)| *count > 0)
            .collect()
    }

    /// Sliding sync sends an unread count change as a `Set` diff.
    pub(crate) fn connect_rooms_changed<F: Fn() + 'static>(&self, f: F) {
        self.store.connect_items_changed(move |_, _, _, _| f());
    }

    /// A `Set` updates its `RoomObject` in place, as a rebuild reruns every construction
    /// fetch. The SDK moves a room as `Remove` plus `Insert`.
    pub(crate) fn apply(&self, diffs: Vec<VectorDiff<Room>>) {
        let removes = diffs.iter().any(removes_rooms);
        let moving: RefCell<HashMap<String, RoomObject>> = RefCell::default();
        for diff in diffs {
            if let VectorDiff::Reset { values } = diff {
                self.reset(values.into_iter().collect());
                continue;
            }
            if let VectorDiff::Remove { index } = &diff {
                let leaving = u32::try_from(*index)
                    .ok()
                    .and_then(|index| self.store.item(index))
                    .and_downcast::<RoomObject>();
                if let Some(object) = leaving {
                    moving.borrow_mut().insert(object.room_id(), object);
                }
            }
            reduce_update(
                &self.store,
                vec![diff],
                |room| {
                    let kept = moving.borrow_mut().remove(room.room_id().as_str());
                    match kept {
                        Some(object) => {
                            object.update_from(&room);
                            object.upcast()
                        }
                        None => self.new_object(&room),
                    }
                },
                |object, room| {
                    object
                        .downcast_ref::<RoomObject>()
                        .map_or(crate::models::reduce::Updated::Mismatch, |existing| {
                            existing.update_from(&room)
                        })
                },
            );
        }
        if removes {
            self.drop_stale_threads();
        }
    }

    fn drop_stale_threads(&self) {
        let mut stores = self.threads.borrow_mut();
        if stores.is_empty() {
            return;
        }
        let held: HashSet<String> = items::<RoomObject>(&self.store)
            .map(|room| room.room_id())
            .collect();
        let dropped: Vec<_> = stores.extract_if(|id, _| !held.contains(id)).collect();
        drop(stores);
        drop(dropped);
    }

    fn reset(&self, rooms: Vec<Room>) {
        let moved = RefCell::new(Vec::new());
        crate::models::reduce::reset_keyed(
            &self.store,
            rooms,
            |room| room.room_id().to_string(),
            |object| object.downcast_ref::<RoomObject>().map(RoomObject::room_id),
            |room| self.new_object(&room),
            |object, room| {
                let changed = object.downcast_ref::<RoomObject>().is_some_and(|existing| {
                    existing.update_from(&room) == crate::models::reduce::Updated::Changed
                });
                if changed {
                    moved.borrow_mut().push(object.clone());
                }
            },
        );
        for object in moved.into_inner() {
            if let Some(at) = self.store.find(&object) {
                self.store.items_changed(at, 1, 1);
            }
        }
    }

    // A mute or server notice tag change sends no SDK diff, so a watcher makes the lists re-read
    // the room.
    fn new_object(&self, room: &Room) -> glib::Object {
        let object = RoomObject::new(room);
        watch_mute(&self.store, &object);
        watch_server_notice(&self.store, &object);
        object.upcast()
    }

    #[cfg(test)]
    pub(crate) fn insert_synthetic(&self, room: &RoomObject) {
        watch_mute(&self.store, room);
        watch_server_notice(&self.store, room);
        self.store.append(room);
    }

    pub(crate) fn clear(&self) {
        self.store.remove_all();
        let dropped = std::mem::take(&mut *self.threads.borrow_mut());
        drop(dropped);
        self.parent_index.borrow_mut().clear();
    }
}

fn removes_rooms(diff: &VectorDiff<Room>) -> bool {
    matches!(
        diff,
        VectorDiff::Clear
            | VectorDiff::PopFront
            | VectorDiff::PopBack
            | VectorDiff::Remove { .. }
            | VectorDiff::Truncate { .. }
            | VectorDiff::Reset { .. }
    )
}

fn property_expr(name: &str) -> gtk::PropertyExpression {
    gtk::PropertyExpression::new(RoomObject::static_type(), gtk::Expression::NONE, name)
}

fn build_space_filter() -> (CurrentSpace, gtk::CustomFilter) {
    let current_space: CurrentSpace = Rc::new(RefCell::new(None));
    let filter = gtk::CustomFilter::new(glib::clone!(
        #[strong]
        current_space,
        move |obj| {
            let Some(room) = obj.downcast_ref::<RoomObject>() else {
                return true;
            };
            match &*current_space.borrow() {
                None => true,
                Some(ids) => ids.contains(&room.room_id()),
            }
        }
    ));
    (current_space, filter)
}

fn build_search_filter() -> (SearchTerm, gtk::CustomFilter) {
    let search_term: SearchTerm = Rc::new(RefCell::new(String::new()));
    let filter = gtk::CustomFilter::new(glib::clone!(
        #[strong]
        search_term,
        move |obj| {
            let term = search_term.borrow();
            if term.is_empty() {
                return true;
            }
            obj.downcast_ref::<RoomObject>()
                .is_some_and(|room| crate::support::casefold::contains(&room.display_name(), &term))
        }
    ));
    (search_term, filter)
}

fn build_view_filter() -> (CurrentView, gtk::CustomFilter) {
    let current_view: CurrentView = Rc::new(RefCell::new(ViewMode::All));
    let filter = gtk::CustomFilter::new(glib::clone!(
        #[strong]
        current_view,
        move |obj| {
            let Some(room) = obj.downcast_ref::<RoomObject>() else {
                return true;
            };
            match *current_view.borrow() {
                ViewMode::All => true,
                ViewMode::Dms => room.is_direct(),
                ViewMode::Favourites => room.is_favourite(),
                ViewMode::Unread => room.has_unread(),
                ViewMode::Mentions => room.mention_count() > 0 || room.has_mention(),
            }
        }
    ));
    (current_view, filter)
}

fn section_filter(
    direct: bool,
    space_filter: &gtk::CustomFilter,
    search_filter: &gtk::CustomFilter,
    view_filter: &gtk::CustomFilter,
) -> gtk::EveryFilter {
    let filter = unified_filter(space_filter, search_filter, view_filter);
    filter.append(bool_filter("is-direct", direct));
    filter.append(bool_filter("is-favourite", false));
    filter.append(bool_filter("is-low-priority", false));
    filter.append(bool_filter("is-server-notice", false));
    filter
}

fn tag_section_filter(
    tag_prop: &str,
    space_filter: &gtk::CustomFilter,
    search_filter: &gtk::CustomFilter,
    view_filter: &gtk::CustomFilter,
) -> gtk::EveryFilter {
    let filter = unified_filter(space_filter, search_filter, view_filter);
    filter.append(bool_filter(tag_prop, true));
    match tag_prop {
        "is-favourite" => filter.append(bool_filter("is-server-notice", false)),
        "is-low-priority" => {
            filter.append(bool_filter("is-favourite", false));
            filter.append(bool_filter("is-server-notice", false));
        }
        _ => {}
    }
    filter
}

fn pass_all() -> gtk::CustomFilter {
    gtk::CustomFilter::new(|_| true)
}

fn home_models(
    sorted: &gtk::SortListModel,
) -> (
    gtk::FilterListModel,
    gtk::FilterListModel,
    gtk::FilterListModel,
) {
    let (space, search, view) = (pass_all(), pass_all(), pass_all());
    let direct = gtk::FilterListModel::new(
        Some(sorted.clone()),
        Some(section_filter(true, &space, &search, &view)),
    );
    let rooms = gtk::FilterListModel::new(
        Some(sorted.clone()),
        Some(section_filter(false, &space, &search, &view)),
    );
    let unread = unified_filter(&space, &search, &view);
    unread.append(bool_filter("has-unread", true));
    let unread = gtk::FilterListModel::new(Some(sorted.clone()), Some(unread));
    (direct, rooms, unread)
}

fn bool_filter(prop: &str, want: bool) -> gtk::BoolFilter {
    let filter = gtk::BoolFilter::new(Some(property_expr(prop)));
    filter.set_invert(!want);
    filter
}

fn unified_filter(
    space_filter: &gtk::CustomFilter,
    search_filter: &gtk::CustomFilter,
    view_filter: &gtk::CustomFilter,
) -> gtk::EveryFilter {
    let filter = gtk::EveryFilter::new();
    filter.append(bool_filter("is-invite", false));
    filter.append(bool_filter("is-space", false));
    filter.append(space_filter.clone());
    filter.append(search_filter.clone());
    filter.append(view_filter.clone());
    filter
}

pub(crate) fn sorter_for(mode: SortMode) -> gtk::Sorter {
    // The SDK `recency` stamp can lag or stay 0 under sliding sync, so sort by `last-ts`.
    let activity = || {
        let latest = gtk::NumericSorter::new(Some(property_expr("last-ts")));
        latest.set_sort_order(gtk::SortType::Descending);
        let recency = gtk::NumericSorter::new(Some(property_expr("recency")));
        recency.set_sort_order(gtk::SortType::Descending);
        let multi = gtk::MultiSorter::new();
        multi.append(latest);
        multi.append(recency);
        multi
    };
    match mode {
        SortMode::Activity => activity().upcast(),
        SortMode::Name => gtk::StringSorter::new(Some(property_expr("display-name"))).upcast(),
    }
}

// The tag resolves late, so notify `store` and the room moves into or out of Server Notices.
fn watch_server_notice(store: &gio::ListStore, room: &RoomObject) {
    let store = store.downgrade();
    room.connect_is_server_notice_notify(move |room| {
        if let Some(at) = store.upgrade().and_then(|s| s.find(room).map(|at| (s, at))) {
            at.0.items_changed(at.1, 1, 1);
        }
    });
}

fn watch_mute(store: &gio::ListStore, room: &RoomObject) {
    let store = store.downgrade();
    let last = std::cell::Cell::new(room.is_muted());
    room.connect_is_muted_notify(move |room| {
        if last.replace(room.is_muted()) == room.is_muted() {
            return;
        }
        if let Some(at) = store.upgrade().and_then(|s| s.find(room).map(|at| (s, at))) {
            at.0.items_changed(at.1, 1, 1);
        }
    });
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod apply_tests;
