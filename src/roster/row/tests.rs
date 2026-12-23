use gtk::prelude::*;
use gtk::subclass::prelude::*;

use super::{badge_label, badge_text, RoomRow};
use crate::models::RoomObject;
use crate::support::time::{ARRIVAL_MS, FRESH_AGE_MS};

fn now_ms() -> u64 {
    u64::try_from(glib::real_time() / 1000).unwrap_or(0)
}

// A full row. A change of `last-ts` doesn't wake it.
fn full_room(last_ts: u64) -> RoomObject {
    let room: RoomObject = glib::Object::new();
    room.set_has_unread(true);
    room.set_last_ts(last_ts);
    room
}

#[test]
fn unbind_closes_open_menu() {
    skip_without_gtk!();
    let room = full_room(1);
    let row = RoomRow::default();
    row.bind(&room);
    let window = gtk::Window::new();
    window.set_child(Some(&row));
    window.present();
    crate::test_support::pump();
    row.show_context_menu();
    let menu = row.imp().context_menu.upgrade().expect("the menu opened");
    assert!(menu.is_visible());
    row.unbind();
    assert!(!menu.is_visible());
    window.destroy();
}

#[test]
fn fresh_row_pulses_and_arms_timer() {
    skip_without_gtk!();
    let room = full_room(now_ms());
    let row = RoomRow::default();
    row.bind(&room);
    assert!(row.has_css_class("recency-fresh"));
    assert!(row.has_css_class("recency-arrive"));
    assert!(row.imp().recency_timer.borrow().is_some());
}

#[test]
fn row_bound_late_skips_pulses() {
    skip_without_gtk!();
    let room = full_room(now_ms() - ARRIVAL_MS - 1_000);
    let row = RoomRow::default();
    row.bind(&room);
    assert!(row.has_css_class("recency-fresh"));
    assert!(!row.has_css_class("recency-arrive"));
}

#[test]
fn new_message_reaches_full_row() {
    skip_without_gtk!();
    let room = full_room(1);
    let row = RoomRow::default();
    row.bind(&room);
    assert!(!row.has_css_class("recency-fresh"));
    room.set_last_ts(now_ms());
    assert!(row.has_css_class("recency-fresh"));
    assert!(row.has_css_class("recency-arrive"));
}

#[test]
fn pulses_and_fresh_mark_expire() {
    skip_without_gtk!();
    let room = full_room(now_ms() - ARRIVAL_MS + 100);
    let row = RoomRow::default();
    row.bind(&room);
    assert!(row.has_css_class("recency-arrive"));
    assert!(crate::test_support::pump_until(
        || !row.has_css_class("recency-arrive")
    ));
    assert!(row.has_css_class("recency-fresh"));

    room.set_last_ts(now_ms() - FRESH_AGE_MS + 100);
    assert!(row.has_css_class("recency-fresh"));
    assert!(crate::test_support::pump_until(
        || !row.has_css_class("recency-fresh")
    ));
    assert!(!row.has_css_class("activity-step-0"));
    assert!(row.has_css_class("activity-step-1"));
    assert!(row.imp().recency_timer.borrow().is_some());
}

#[test]
fn offscreen_row_takes_stage() {
    use super::super::liveliness::{set_row_stage, RowStage};

    skip_without_gtk!();
    set_row_stage(RowStage::Rows);
    let row = RoomRow::default();
    row.bind(&full_room(now_ms()));
    assert!(row.imp().name_label.get_visible());
    set_row_stage(RowStage::Icons);
    let window = gtk::Window::builder().child(&row).build();
    window.present();
    assert!(crate::test_support::pump_until(|| row.is_mapped()));
    assert!(
        !row.imp().name_label.get_visible(),
        "icons stage hides name"
    );
    window.destroy();
    set_row_stage(RowStage::Rows);
}

#[test]
fn old_room_timer_stops_date() {
    skip_without_gtk!();
    let room = full_room(now_ms() - crate::support::time::WARM_AGE_MS);
    let row = RoomRow::default();
    row.bind(&room);
    assert!(row.imp().recency_timer.borrow().is_some());
    let room = full_room(now_ms() - crate::support::time::ROW_DATE_AGE_MS);
    row.bind(&room);
    assert!(row.imp().recency_timer.borrow().is_none());
}

#[test]
fn unbind_cancels_recency_timer() {
    skip_without_gtk!();
    let row = RoomRow::default();
    row.bind(&full_room(now_ms()));
    row.unbind();
    assert!(row.imp().recency_timer.borrow().is_none());
    // A rebind to a quiet room cancels the previous room's timer.
    row.bind(&full_room(now_ms()));
    row.bind(&full_room(1));
    assert!(row.imp().recency_timer.borrow().is_none());
    assert!(!row.has_css_class("recency-fresh"));
}

#[test]
fn mention_badge_leads_with_at() {
    assert_eq!(badge_label(3, false, true), "3");
    assert_eq!(badge_label(3, true, true), "@\u{2009}3");
    assert_eq!(badge_label(0, false, true), badge_text(0));
}

#[test]
fn mention_keeps_at_sign_when_count_off() {
    assert_eq!(badge_label(3, true, false), "@");
    assert_eq!(badge_label(3, false, false), badge_text(0));
}

#[test]
fn tint_off_adds_no_step_class() {
    if !crate::test_support::use_build_schema() {
        return;
    }
    skip_without_gtk!();
    crate::settings::ROSTER_RECENCY_TINT.set(false);
    let row = RoomRow::default();
    row.bind(&full_room(now_ms()));
    assert!(!row.has_css_class("recency-tint"));
    assert!(!row.has_css_class("activity-step-0"));
    assert!(
        row.has_css_class("recency-fresh"),
        "the edge has its own switch"
    );
}

#[test]
fn fresh_edge_off_skips_pulse() {
    if !crate::test_support::use_build_schema() {
        return;
    }
    skip_without_gtk!();
    crate::settings::ROSTER_FRESH_EDGE.set(false);
    let row = RoomRow::default();
    row.bind(&full_room(now_ms()));
    assert!(!row.has_css_class("recency-fresh"));
    assert!(!row.has_css_class("recency-arrive"));
    assert!(
        row.has_css_class("recency-tint"),
        "the tint has its own switch"
    );
}

#[test]
fn space_dot_off_clears_chip() {
    if !crate::test_support::use_build_schema() {
        return;
    }
    skip_without_gtk!();
    crate::settings::ROSTER_SPACE_DOT.set(false);
    crate::settings::ROSTER_SPACE_NAME.set(true);
    let room = full_room(1);
    room.set_parent_space_id("!space:example.org");
    room.set_parent_space_name("Team");
    let row = RoomRow::default();
    row.bind(&room);
    assert_eq!(row.imp().space_chip.css_classes(), ["space-chip"]);
    assert!(
        row.imp().space_label.get_visible(),
        "the name has its own switch"
    );
}

#[test]
fn space_name_starts_hidden() {
    if !crate::test_support::use_build_schema() {
        return;
    }
    skip_without_gtk!();
    let room = full_room(1);
    room.set_parent_space_id("!space:example.org");
    room.set_parent_space_name("Team");
    let row = RoomRow::default();
    row.bind(&room);
    assert!(!row.imp().space_label.get_visible());
    assert_eq!(row.imp().space_chip.css_classes().len(), 2);
}

#[test]
fn typing_off_hides_dots() {
    if !crate::test_support::use_build_schema() {
        return;
    }
    skip_without_gtk!();
    crate::settings::ROSTER_TYPING_DOTS.set(false);
    let room = full_room(1);
    room.set_room_id("!room:example.org");
    crate::models::typing::store().set("!room:example.org", vec!["@alice:example.org".into()]);
    let row = RoomRow::default();
    row.bind(&room);
    assert!(!row.imp().typing_dots.get_visible());
    assert!(!row.imp().avatar_typing.get_visible());
    crate::models::typing::store().clear();
}

#[test]
fn call_mark_off_hides_icon() {
    if !crate::test_support::use_build_schema() {
        return;
    }
    skip_without_gtk!();
    crate::settings::ROSTER_CALL_MARK.set(false);
    let room = full_room(1);
    room.set_call_count(2);
    let row = RoomRow::default();
    row.bind(&room);
    assert!(!row.imp().call_mark.get_visible());
}

#[test]
fn lock_mark_follows_room() {
    use crate::domain::trust_text::RoomLock;

    if !crate::test_support::use_build_schema() {
        return;
    }
    skip_without_gtk!();
    crate::settings::ROSTER_LOCK_MARK.set(true);
    let room = full_room(1);
    let row = RoomRow::default();
    row.bind(&room);
    let mark = row.imp().lock_mark.get();
    assert!(!mark.get_visible(), "unknown state shows nothing");
    room.set_lock(RoomLock::Open);
    assert!(mark.get_visible());
    assert_eq!(
        mark.icon_name().as_deref(),
        Some("channel-insecure-symbolic")
    );
    room.set_lock(RoomLock::Encrypted);
    assert_eq!(mark.icon_name().as_deref(), Some("channel-secure-symbolic"));
}

#[test]
fn lock_mark_starts_hidden() {
    if !crate::test_support::use_build_schema() {
        return;
    }
    skip_without_gtk!();
    let room = crate::test_support::room_object("!room:example.org", "Kickoff");
    room.set_lock(crate::domain::trust_text::RoomLock::Encrypted);
    let row = RoomRow::default();
    let item: gtk::ListItem = glib::Object::new();
    row.set_list_item(Some(&item));
    row.bind(&room);
    assert!(!row.imp().lock_mark.get_visible());
    let said = item.accessible_label();
    assert!(!said.is_empty() && !said.contains("Encrypted"), "{said}");
}

#[test]
fn count_off_shows_dot_badge() {
    if !crate::test_support::use_build_schema() {
        return;
    }
    skip_without_gtk!();
    crate::settings::ROSTER_UNREAD_COUNT.set(false);
    let room = full_room(1);
    room.set_unread_count(5);
    let row = RoomRow::default();
    row.bind(&room);
    let badge = row.imp().badge_label.get();
    assert!(badge.has_css_class("dot"));
    assert_eq!(badge.label(), badge_text(0));
    room.set_has_mention(true);
    row.bind(&room);
    assert_eq!(badge.label(), "@");
    assert!(badge.has_css_class("mention"));
}

#[test]
fn open_window_edge_off_drops_class() {
    if !crate::test_support::use_build_schema() {
        return;
    }
    skip_without_gtk!();
    crate::settings::ROSTER_OPEN_WINDOW_EDGE.set(false);
    let room = full_room(1);
    room.set_is_open_apart(true);
    let row = RoomRow::default();
    row.bind(&room);
    assert!(!row.has_css_class("room-open-apart"));
}

#[test]
fn faces_stage_hides_thread_arrow() {
    use super::super::liveliness::RowStage;
    assert!(super::is_thread_toggle_visible(true, RowStage::Names));
    assert!(!super::is_thread_toggle_visible(true, RowStage::Icons));
    assert!(!super::is_thread_toggle_visible(false, RowStage::Names));
}

#[test]
fn marks_off_leave_announcement() {
    if !crate::test_support::use_build_schema() {
        return;
    }
    skip_without_gtk!();
    let room = crate::test_support::room_object("!said:example.org", "Kickoff");
    room.set_call_count(2);
    crate::models::typing::store().set("!said:example.org", vec!["@alice:example.org".into()]);
    let row = RoomRow::default();
    let item: gtk::ListItem = glib::Object::new();
    row.set_list_item(Some(&item));
    row.bind(&room);
    let both = item.accessible_label();
    assert!(both.contains("call") && both.contains("typing"), "{both}");
    crate::settings::ROSTER_CALL_MARK.set(false);
    crate::settings::ROSTER_TYPING_DOTS.set(false);
    row.bind(&room);
    let said = item.accessible_label();
    assert!(!said.contains("call") && !said.contains("typing"), "{said}");
    crate::models::typing::store().clear();
}
