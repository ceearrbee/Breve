//! Expression picker and packs: pending answers, and per-room emoticons for each composer.

use adw::subclass::prelude::*;
use gtk::prelude::*;

#[test]
fn closed_picker_discards_pending_answers() {
    skip_without_gtk!();
    let (view, _rx) = super::view_with_command();
    let shell = view.build_expression_shell(&crate::chat::PickTarget::Send);
    let imp = view.imp();
    let (gif, search, sticker) = (
        imp.picker.gif_generation.bump(),
        imp.picker.search_generation.bump(),
        imp.picker.sticker_generation.current(),
    );
    shell.widget().emit_by_name::<()>("closed", &[]);
    assert!(!imp.picker.gif_generation.is_current(gif), "a GIF page");
    assert!(!imp.picker.search_generation.is_current(search), "a search");
    assert!(
        !imp.picker.sticker_generation.is_current(sticker),
        "a pack load"
    );
}

#[test]
fn thread_composer_gets_room_loads() {
    skip_without_gtk!();
    let (_server, rooms) = super::mock_rooms(&["!loads:example.org"]);
    let view = crate::chat::ChatView::default();
    view.open_thread(
        &rooms[0],
        matrix_sdk::ruma::owned_event_id!("$root:example.org"),
    );
    assert!(
        view.imp().composer.pending_loads.borrow().is_some(),
        "thread view parks loads"
    );
}

#[test]
fn refreshing_packs_reloads_emoticons() {
    skip_without_gtk!();
    let (_server, rooms) = super::mock_rooms(&["!packs:example.org"]);
    let view = crate::chat::ChatView::default();
    view.imp().room.replace(Some(rooms[0].clone()));
    view.imp()
        .composer
        .complete
        .emoticons
        .replace(vec![crate::chat::stickers::Emoticon {
            shortcode: "gone".to_owned(),
            body: "gone".to_owned(),
            url: matrix_sdk::ruma::mxc_uri!("mxc://example.org/gone").to_owned(),
            info: matrix_sdk::ruma::events::room::ImageInfo::new(),
        }]);
    let grid = crate::chat::expression_sticker_pack::StickerGrid {
        sections: gtk::Box::new(gtk::Orientation::Vertical, 0),
        needle: std::rc::Rc::default(),
    };
    view.refresh_sticker_packs(&grid);
    assert!(
        super::settle_until(|| view
            .imp()
            .composer
            .complete
            .stickers_fetched
            .get()
            .is_some()),
        "the packs did not load"
    );
    assert!(
        view.imp().composer.complete.emoticons.borrow().is_empty(),
        "the old emoticons stay"
    );
}

#[test]
fn reaction_picker_leaves_composer_opener() {
    skip_without_gtk!();
    let (view, _rx) = super::view_with_command();
    view.ensure_expression_picker();
    let imp = view.imp();
    let slots = || {
        imp.picker
            .search_opener
            .borrow()
            .as_ref()
            .map(std::rc::Rc::as_ptr)
    };
    let composer = slots();
    assert!(composer.is_some());
    let id = crate::matrix::TimelineEventItemId::EventId(matrix_sdk::ruma::owned_event_id!(
        "$react:example.org"
    ));
    let reaction = view.build_expression_shell(&crate::chat::PickTarget::React(id));
    assert_eq!(slots(), composer);
    drop(reaction);
}

#[test]
fn consent_reruns_search() {
    if !crate::test_support::use_build_schema() {
        return;
    }
    let _dirs = crate::test_support::isolate_user_dirs();
    skip_without_gtk!();
    let search = gtk::SearchEntry::new();
    let ran = std::rc::Rc::new(std::cell::Cell::new(false));
    search.connect_activate({
        let ran = std::rc::Rc::clone(&ran);
        move |_| ran.set(true)
    });
    crate::chat::expression_search::search_after_consent(&search)();
    assert!(ran.get());
    assert!(crate::settings::SEARCH_CONSENT.get());
}

#[test]
fn pack_refresh_holds_view_weakly() {
    skip_without_gtk!();
    let (_runtime, _server, room) = crate::test_support::mock_room();
    let view = crate::chat::ChatView::default();
    view.imp()
        .room
        .replace(Some(crate::models::RoomObject::new(&room)));
    let grid = crate::chat::expression_sticker_pack::StickerGrid {
        sections: gtk::Box::new(gtk::Orientation::Vertical, 0),
        needle: std::rc::Rc::default(),
    };
    view.refresh_sticker_packs(&grid);
    crate::test_support::pump();
    crate::test_support::assert_dropped(view);
}

#[test]
fn stale_pack_refresh_ignored() {
    skip_without_gtk!();
    let (_server, rooms) = super::mock_rooms(&["!older:example.org"]);
    let view = crate::chat::ChatView::default();
    view.imp().room.replace(Some(rooms[0].clone()));
    let grid = crate::chat::expression_sticker_pack::StickerGrid {
        sections: gtk::Box::new(gtk::Orientation::Vertical, 0),
        needle: std::rc::Rc::default(),
    };
    view.refresh_sticker_packs(&grid);
    view.imp().picker.pack_refresh.bump();
    assert!(
        !super::settle_until(|| view
            .imp()
            .composer
            .complete
            .stickers_fetched
            .get()
            .is_some()),
        "the older answer landed"
    );
}

#[test]
fn room_switch_drops_preview() {
    skip_without_gtk!();
    let view = crate::chat::ChatView::default();
    let preview = view.imp().composer.preview_generation.bump();
    view.reset_view(false);
    assert!(!view.imp().composer.preview_generation.is_current(preview));
}

#[test]
fn consented_fill_survives_close() {
    let picker = crate::chat::imp::PickerState::default();
    let asked = picker.gif_generation.bump();
    picker.retire_requests();
    let stamp = picker.consent_stamp(asked);
    assert!(picker.gif_generation.is_current(stamp), "the fill lands");

    let asked = picker.gif_generation.bump();
    let _newer = picker.gif_generation.bump();
    assert!(!picker
        .gif_generation
        .is_current(picker.consent_stamp(asked)));
}

#[test]
fn room_switch_drops_send_picker() {
    skip_without_gtk!();
    let view = crate::chat::ChatView::default();
    view.ensure_expression_picker();
    assert!(view.imp().picker.shell.borrow().is_some());
    view.reset_view(false);
    assert!(view.imp().picker.shell.borrow().is_none());
    assert!(view.imp().expression_button.popover().is_none());
}

fn picker_stack(shell: &gtk::Widget) -> adw::ViewStack {
    let child = shell
        .downcast_ref::<gtk::Popover>()
        .and_then(gtk::prelude::PopoverExt::child)
        .expect("the picker's content");
    crate::support::widgets::descendant(&child).expect("the tabs")
}

#[test]
fn blocked_search_asks_consent_first() {
    if !crate::test_support::use_build_schema() {
        return;
    }
    skip_without_gtk!();
    crate::support::parent_lock::hold(Some(crate::domain::parental::Settings::default()));
    crate::support::parent_lock::lock();
    let (view, _rx) = super::view_with_command();
    let window = adw::Window::builder().content(&view).build();
    window.present();
    let shell = view.build_expression_shell(&crate::chat::PickTarget::Send);
    picker_stack(&shell.widget()).set_visible_child_name("search");
    let child = shell.0.child().expect("the picker's content");
    let search =
        crate::support::widgets::descendant::<gtk::SearchEntry>(&child).expect("a search box");
    search.set_text("cats");
    let generation = &view.imp().picker.search_generation;
    let before = generation.current();

    crate::settings::SEARCH_CONSENT.set(false);
    search.emit_activate();
    let question =
        adw::prelude::AdwWindowExt::visible_dialog(&window).expect("the consent question");
    adw::prelude::AdwDialogExt::force_close(&question);

    crate::settings::SEARCH_CONSENT.set(true);
    search.emit_activate();
    assert!(generation.is_current(before), "no search started");
    window.destroy();
    crate::support::parent_lock::hold(None);
}

#[test]
fn blocked_reaction_picker_hides_search() {
    if !crate::test_support::use_build_schema() {
        return;
    }
    skip_without_gtk!();
    crate::settings::IMAGE_REACTIONS_ENABLED.set(true);
    let (view, _rx) = super::view_with_command();
    let shows = |target| {
        let shell = view.build_expression_shell(&target);
        let stack = picker_stack(&shell.widget());
        let child = stack.child_by_name("search").expect("the Search tab");
        // The page's own flag hides its button too.
        stack.page(&child).is_visible()
    };
    let react = || crate::chat::PickTarget::React(super::an_id());
    crate::support::parent_lock::hold(None);
    assert!(shows(react()));
    crate::support::parent_lock::hold(Some(crate::domain::parental::Settings::default()));
    assert!(!shows(react()));
    assert!(shows(crate::chat::PickTarget::Send));
    crate::support::parent_lock::hold(None);
}

#[test]
fn blocked_gif_tab_names_parent() {
    if !crate::test_support::use_build_schema() {
        return;
    }
    skip_without_gtk!();
    crate::support::parent_lock::hold(Some(crate::domain::parental::Settings::default()));
    let view = crate::chat::ChatView::default();
    let tab = crate::chat::ChatView::build_gif_tab();
    let search = gtk::SearchEntry::new();
    view.picker_refresh_gifs(&tab, &search)();
    assert_eq!(
        tab.container.visible_child_name().as_deref(),
        Some("blocked")
    );
    crate::support::parent_lock::hold(None);
}
