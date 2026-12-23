use std::collections::HashMap;
use std::time::Duration;

use adw::subclass::prelude::*;
use gtk::prelude::*;

use super::ChatView;
use crate::models::TimelineItemObject;
use crate::support::session_scope::{LocalScoped, LocalScopedKey};

pub(super) mod return_place;

pub(super) const FIND_FOR: Duration = Duration::from_millis(600);
const SETTLE_TICKS: u32 = 5;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Place {
    Bottom,
    At { event_id: String, offset: f64 },
}

thread_local! {
    // Keyed by room ID alone and cleared when the session ends.
    static PLACES: LocalScoped<HashMap<String, Place>> = const { LocalScoped::new(HashMap::new) };
}

pub(super) fn remember(room_id: &str, place: Place) {
    PLACES.with_borrow_mut(|places| places.insert(room_id.to_owned(), place));
}

pub(super) fn recall(room_id: &str) -> Option<(String, f64)> {
    PLACES.with_borrow(|places| match places.get(room_id) {
        Some(Place::At { event_id, offset }) => Some((event_id.clone(), *offset)),
        _ => None,
    })
}

/// `rows` are (event ID, top, height) of each realized row, in any order.
pub(super) fn place_of(pinned: bool, rows: &[(String, f64, f64)]) -> Option<Place> {
    if pinned {
        return Some(Place::Bottom);
    }
    rows.iter()
        .filter(|(event_id, top, height)| !event_id.is_empty() && top + height > 0.0)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(event_id, top, _)| Place::At {
            event_id: event_id.clone(),
            offset: *top,
        })
}

impl ChatView {
    pub(super) fn save_place(&self) {
        let imp = self.imp();
        // A view at a message isn't a live position, and a walk back hasn't reached its place yet,
        // so keep the saved one.
        if imp.is_thread.get()
            || imp.read.pending_place.borrow().is_some()
            || self.is_focused()
            || self.walking_to_place()
        {
            return;
        }
        let Some(room_id) = imp
            .room
            .borrow()
            .as_ref()
            .map(crate::models::RoomObject::room_id)
        else {
            return;
        };
        if let Some(place) = self.current_place() {
            remember(&room_id, place);
        }
    }

    pub(super) fn current_place(&self) -> Option<Place> {
        let imp = self.imp();
        if !imp.opened.get() {
            return None;
        }
        let scrolled = imp.scrolled.get();
        let rows: Vec<(String, f64, f64)> =
            super::unread_jump::realized_rows(imp.timeline_list.upcast_ref())
                .iter()
                .filter_map(|row| {
                    let event_id = row
                        .imp()
                        .bound_item
                        .borrow()
                        .as_ref()
                        .map(TimelineItemObject::event_id)?;
                    let bounds = row.compute_bounds(&scrolled)?;
                    Some((event_id, f64::from(bounds.y()), f64::from(bounds.height())))
                })
                .collect();
        place_of(imp.scroll.stick_bottom.get(), &rows)
    }

    pub(super) fn try_restore_place(&self) {
        let Some((event_id, offset)) = self.imp().read.pending_place.borrow().clone() else {
            return;
        };
        let list = self.imp().timeline_list.get();
        // A collapsed anchor expands its run again, as when saved. A collapsed leader stays
        // collapsed.
        let Some((position, _)) = self.loaded_or_revealed(&event_id, false) else {
            return;
        };
        self.imp().read.pending_place.replace(None);
        self.imp().trim.walk_on_miss.replace(None);
        list.scroll_to(position, gtk::ListScrollFlags::empty(), None);
        // The row is realized in a later frame's layout, not always the next frame's.
        let ticks = std::cell::Cell::new(0);
        self.add_tick_callback(move |view, _| {
            ticks.set(ticks.get() + 1);
            if view.settle_on(&event_id, offset) || ticks.get() >= SETTLE_TICKS {
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    fn settle_on(&self, event_id: &str, offset: f64) -> bool {
        let scrolled = self.imp().scrolled.get();
        let row = super::unread_jump::realized_rows(self.imp().timeline_list.upcast_ref())
            .into_iter()
            .find(|row| {
                row.imp()
                    .bound_item
                    .borrow()
                    .as_ref()
                    .is_some_and(|item| item.has_event_id(event_id))
            });
        let Some(bounds) = row.and_then(|row| row.compute_bounds(&scrolled)) else {
            return false;
        };
        let adj = scrolled.vadjustment();
        adj.set_value(adj.value() + f64::from(bounds.y()) - offset);
        true
    }

    pub(super) fn arm_place_fallback(&self) {
        let weak = self.downgrade();
        let round = self.imp().read.place_round.get();
        glib::timeout_add_local_once(FIND_FOR, move || {
            if let Some(view) = weak.upgrade() {
                view.place_missed(round);
            }
        });
    }

    pub(super) fn place_missed(&self, round: u32) {
        let imp = self.imp();
        if !imp.read.drop_place(round) {
            return;
        }
        let walk = imp
            .trim
            .walk_on_miss
            .take()
            .filter(|_| !imp.is_thread.get());
        match walk {
            Some(event_id) => {
                self.walk_to_place(&event_id);
            }
            None => self.scroll_to_bottom(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, top: f64, height: f64) -> (String, f64, f64) {
        (id.to_owned(), top, height)
    }

    #[test]
    fn timeline_at_bottom_saves_bottom() {
        assert_eq!(
            place_of(true, &[row("$a", 10.0, 40.0)]),
            Some(Place::Bottom)
        );
    }

    #[test]
    fn first_visible_row_is_place() {
        let rows = [
            row("$c", 90.0, 30.0),
            row("$a", -80.0, 40.0),
            row("$b", -20.0, 50.0),
        ];
        assert_eq!(
            place_of(false, &rows),
            Some(Place::At {
                event_id: "$b".to_owned(),
                offset: -20.0
            }),
            "cut row is place"
        );
    }

    #[test]
    fn row_without_event_no_place() {
        assert_eq!(place_of(false, &[row("", 0.0, 20.0)]), None);
        assert_eq!(place_of(false, &[]), None);
    }

    #[test]
    fn only_off_bottom_place_recalled() {
        remember("!a:example.org", Place::Bottom);
        assert_eq!(recall("!a:example.org"), None);
        remember(
            "!a:example.org",
            Place::At {
                event_id: "$e".to_owned(),
                offset: 12.0,
            },
        );
        assert_eq!(recall("!a:example.org"), Some(("$e".to_owned(), 12.0)));
        assert_eq!(recall("!b:example.org"), None, "another room has none");
    }
}
