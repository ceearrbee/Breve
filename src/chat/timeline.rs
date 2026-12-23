use gettextrs::gettext;

use super::row::ChatRow;
use super::*;
use crate::support::widgets::list_item;

const LONG_ROOM_PAGES: u32 = 8;

impl super::ChatView {
    pub(super) fn read_room_event_settings(&self, room_id: &str) {
        let view = crate::settings::room_event_view(room_id);
        self.imp().show_technical.set(view.open);
        self.imp().event_choices.set(view.choices);
    }

    pub(super) fn after_log_updated(&self, shape: crate::models::BatchShape) {
        let imp = self.imp();
        let regroup = |log: &TimelineLog| {
            log.recompute_tech_groups(imp.show_technical.get(), imp.event_choices.get())
        };
        let earlier_changed = imp.earlier.log.get().is_some_and(regroup);
        let tech_changed = imp.log.get().is_some_and(regroup) || earlier_changed;
        if let Some((filter, change)) = self
            .imp()
            .filter
            .get()
            .zip(filter_change(shape, tech_changed))
        {
            // A filter run can briefly reset the scroll, and `value-changed` then decides on
            // follow. The passing rows can change, so clear the content memo.
            self.invalidate_content_present();
            filter.changed(change);
        }
        self.update_page();
    }

    pub(super) fn pushed_content(&self, log: &TimelineLog, pushed: usize) -> bool {
        if pushed == 0 {
            return false;
        }
        let filter = self.imp().filter.get();
        let store = log.model();
        let total = store.n_items();
        let first = total.saturating_sub(u32::try_from(pushed).unwrap_or(u32::MAX));
        has_new_content((first..total).filter_map(|index| {
            let item = store.item(index).and_downcast::<TimelineItemObject>()?;
            let shown = filter.is_none_or(|filter| filter.match_(&item));
            Some((item.kind(), shown))
        }))
    }

    pub(super) fn note_bound_row(&self, position: u32) {
        let window = match self.imp().bound_window.get() {
            Some((low, high)) => (low.min(position), high.max(position)),
            None => (position, position),
        };
        self.imp().bound_window.set(Some(window));
        let trigger = self.imp().media_sweep_trigger.get_or_init(|| {
            Box::new(crate::support::debounce::coalesce(
                2000,
                weak!(self as view, move || view.sweep_far_media()),
            ))
        });
        trigger();
    }

    fn sweep_far_media(&self) {
        let Some((low, high)) = self.imp().bound_window.take() else {
            return;
        };
        let Some(log) = self.imp().log.get() else {
            return;
        };
        // Bound positions index the filtered list, not the timeline, so keep rows by identity.
        let Some(shown) = self.imp().timeline_list.model() else {
            return;
        };
        let Some(keep) = media_keep_items(shown.upcast_ref(), low, high) else {
            return;
        };
        let released = log.release_media_except(&keep)
            + self
                .imp()
                .earlier
                .log
                .get()
                .map_or(0, |earlier| earlier.release_media_except(&keep));
        if released > 0 {
            tracing::debug!(released, total = shown.n_items(), "released far media");
        }
    }

    pub(crate) fn update_page(&self) {
        let page = if self.has_visible_content() {
            "chat"
        } else if self.imp().load_failed.get() {
            "load-failed"
        } else if self.imp().opened.get() {
            "no-content"
        } else {
            "loading"
        };
        self.imp()
            .show_technical_button
            .set_visible(page == "no-content" && self.has_hidden_technical());
        self.imp().stack.set_visible_child_name(page);
        if page == "no-content" {
            self.autofill_if_needed();
        }
    }

    fn has_hidden_technical(&self) -> bool {
        if self.imp().show_technical.get() {
            return false;
        }
        let Some(log) = self.imp().log.get() else {
            return false;
        };
        let model = log.model();
        crate::support::list_model::items::<TimelineItemObject>(&model)
            .any(|item| item.kind() == ItemKind::Technical)
    }

    pub(crate) fn room_events_for(
        &self,
        open: bool,
        choices: crate::models::RoomEventChoices,
    ) -> Vec<(String, String)> {
        let Some(log) = self.imp().log.get() else {
            return Vec::new();
        };
        let model = log.model();
        let rows = crate::support::list_model::items::<TimelineItemObject>(&model).map(|item| {
            (
                item.kind(),
                item.room_event_class(),
                item.body(),
                item.timestamp(),
            )
        });
        hidden_room_events(rows, open, choices)
    }

    pub(super) fn has_visible_content(&self) -> bool {
        if let Some(known) = self.imp().content_present.get() {
            return known;
        }
        let present = self.imp().filtered.get().is_some_and(|model| {
            crate::support::list_model::items::<TimelineItemObject>(model)
                .any(|item| counts_as_content(item.kind()))
        });
        self.imp().content_present.set(Some(present));
        present
    }

    pub(super) fn invalidate_content_present(&self) {
        self.imp().content_present.set(None);
    }

    pub(super) fn at_bottom(&self) -> bool {
        let adj = self.imp().scrolled.vadjustment();
        at_bottom_value(adj.value(), adj.page_size(), adj.upper())
    }

    pub(super) fn set_sticky(&self, sticky: bool) {
        let sticky = sticky && !self.is_focused();
        self.imp().scroll.stick_bottom.set(sticky);
    }

    /// Our own scroll moves `upper`, and the early return keeps that from looping.
    pub(super) fn on_scroll_max_changed(&self) {
        if self.imp().scroll.auto_scrolling.get() {
            return;
        }
        if self.imp().scroll.stick_bottom.get() {
            self.scroll_to_bottom();
        } else {
            self.update_jump_indicators();
        }
        self.autofill_if_needed();
    }

    /// `scroll_to` on a partly realized row stops short, so keep pushing to the end until it
    /// arrives.
    pub(super) fn on_scroll_value_changed(&self) {
        let at_bottom = self.at_bottom();
        if self.imp().scroll.follow.user_scrolled() {
            self.imp().scroll.auto_scrolling.set(false);
        }
        if pushes_to_end(self.imp().scroll.auto_scrolling.get(), at_bottom) {
            self.imp()
                .scrolled
                .emit_scroll_child(gtk::ScrollType::End, false);
            return;
        }
        self.imp().scroll.auto_scrolling.set(false);
        let pinned = self.pin_after_value_change(at_bottom);
        self.set_sticky(pinned);
        if pinned && !at_bottom {
            self.scroll_to_bottom();
        }
        if at_bottom {
            self.imp().new_activity.set(false);
            if self.imp().read.defer_fully_read.replace(false) {
                self.request_receipt(true);
            }
        }
        self.update_jump_indicators();
        let adj = self.imp().scrolled.vadjustment();
        if should_paginate(false, adj.value(), adj.upper(), adj.page_size()) {
            self.page_older();
            self.count_page_back();
        }
        self.request_newer_if_needed();
        self.autofill_if_needed();
    }

    fn count_page_back(&self) {
        let Some(pages) = self.imp().scroll.count_page_back() else {
            return;
        };
        if pages >= LONG_ROOM_PAGES {
            crate::onboarding::tips::maybe_show(
                crate::onboarding::state::TipId::LongRoom,
                self,
                false,
            );
        }
    }

    fn autofill_if_needed(&self) {
        if self
            .imp()
            .scroll
            .spend_autofill(|| self.needs_more_history())
        {
            self.page_older();
        }
    }

    pub(super) fn update_jump_indicators(&self) {
        let imp = self.imp();
        let away = !self.at_bottom();
        let new_activity = away && imp.new_activity.get();
        let was_revealed = imp.new_activity_revealer.reveals_child();
        imp.new_activity_revealer.set_reveal_child(new_activity);
        imp.jump_revealer.set_reveal_child(away && !new_activity);
        self.show_return_pills();
        self.update_unread_jump();
        if new_activity && !was_revealed {
            crate::support::announce::announce(
                &*imp.new_activity_button,
                &gettext("New messages"),
                gtk::AccessibleAnnouncementPriority::High,
            );
        }
    }

    pub(super) fn announce_arrival(&self) {
        let imp = self.imp();
        let Some(log) = imp.log.get() else {
            return;
        };
        let last = log.len().checked_sub(1).and_then(|i| log.model().item(i));
        let Some(item) = last.and_downcast::<TimelineItemObject>() else {
            return;
        };
        if item.is_own() || item.kind() != ItemKind::Message {
            return;
        }
        let said = arrival_wording(&item.sender(), &item.body(), item.is_emote());
        if said.is_empty() {
            return;
        }
        crate::support::announce::announce(
            &*imp.timeline_list,
            &said,
            gtk::AccessibleAnnouncementPriority::Medium,
        );
    }

    pub(super) fn needs_more_history(&self) -> bool {
        let adj = self.imp().scrolled.vadjustment();
        let no_overflow = adj.upper() <= adj.page_size();
        no_overflow && !self.history_reached_start()
    }

    pub(super) fn scroll_to_bottom(&self) {
        self.set_sticky(true);
        // Out of sight the adjustment is stale and says "at the end". The next map does the scroll.
        if !self.is_mapped() {
            self.imp().scroll.follow.repin_on_map.set(true);
            return;
        }
        // Don't set the guard at the bottom: a stuck guard ignores the next real `upper` change.
        if self.at_bottom() {
            return;
        }
        let list = self.imp().timeline_list.get();
        let Some(_) = list.model().map(|model| model.n_items()).filter(|n| *n > 0) else {
            return;
        };
        self.imp().scroll.auto_scrolling.set(true);
        // Run on idle, as the row doesn't exist yet. No `FOCUS`: GTK would scroll to the focused
        // row on each realize and end the follow.
        let view = self.downgrade();
        glib::idle_add_local_once(move || {
            let Some(view) = view.upgrade() else {
                return;
            };
            // Re-read the count: a reset can empty the store before the idle, and scrolling past
            // the end is a GTK critical.
            let Some(count) = list.model().map(|model| model.n_items()).filter(|n| *n > 0) else {
                view.imp().scroll.auto_scrolling.set(false);
                return;
            };
            let before = view.imp().scrolled.vadjustment().value();
            list.scroll_to(count - 1, gtk::ListScrollFlags::empty(), None);
            view.drop_stalled_guard(before);
        });
    }

    // A hidden view draws no frame, so drop the guard at once.
    fn drop_stalled_guard(&self, before: f64) {
        if !self.is_mapped() {
            self.imp().scroll.auto_scrolling.set(false);
            return;
        }
        // A tick runs before the layout of its frame, where the scroll applies, so skip the first
        // tick.
        let first = std::cell::Cell::new(true);
        self.add_tick_callback(move |view, _| {
            if first.replace(false) {
                return glib::ControlFlow::Continue;
            }
            let imp = view.imp();
            let now = imp.scrolled.vadjustment().value();
            if scroll_stalled(imp.scroll.auto_scrolling.get(), before, now) {
                imp.scroll.auto_scrolling.set(false);
                if !view.at_bottom() {
                    imp.scrolled.emit_scroll_child(gtk::ScrollType::End, false);
                }
            }
            glib::ControlFlow::Break
        });
    }

    pub(super) fn animate_jump_to_latest(&self) {
        self.stop_walk();
        if let Some(previous) = self.imp().scroll.jump_animation.take() {
            previous.pause();
        }
        let adj = self.imp().scrolled.vadjustment();
        let target_value = jump_target(adj.upper(), adj.page_size());
        if !crate::appearance::motion_allowed() || (target_value - adj.value()).abs() < 1.0 {
            self.scroll_to_bottom();
            return;
        }

        let target = adw::CallbackAnimationTarget::new(weak!(self as view, move |value| {
            view.imp().scrolled.vadjustment().set_value(value);
        }));
        let animation = adw::TimedAnimation::new(
            &self.imp().scrolled.get(),
            adj.value(),
            target_value,
            300,
            target,
        );
        animation.set_easing(adw::Easing::EaseInOutCubic);
        animation.connect_done(weak!(self as view, move |_| {
            view.imp().scroll.jump_animation.replace(None);
            view.scroll_to_bottom();
        }));
        animation.play();
        self.imp().scroll.jump_animation.replace(Some(animation));
    }

    /// Returns `false` if not loaded. The jump leaves the follow, else a growing image would pull
    /// the timeline back to the end.
    pub(crate) fn scroll_to_event(&self, event_id: &str, leader: bool) -> bool {
        self.flush_pending_filter();
        let Some((position, _)) = self.loaded_or_revealed(event_id, leader) else {
            return false;
        };
        self.scroll_to_position(position);
        true
    }

    pub(crate) fn flush_pending_filter(&self) {
        let (filter, rest) = self.imp().pending_updates.get().take_filter();
        if filter {
            self.imp().pending_updates.set(rest);
            self.refresh_show_technical();
        }
    }

    pub(crate) fn scroll_to_position(&self, position: u32) {
        self.imp().scroll.auto_scrolling.set(false);
        self.set_sticky(false);
        self.imp()
            .timeline_list
            .scroll_to(position, gtk::ListScrollFlags::FOCUS, None);
    }

    pub(crate) fn loaded_event(&self, event_id: &str) -> Option<(u32, TimelineItemObject)> {
        self.loaded_event_near(event_id, None)
    }

    pub(crate) fn loaded_or_revealed(
        &self,
        event_id: &str,
        leader: bool,
    ) -> Option<(u32, TimelineItemObject)> {
        let found = self.loaded_event(event_id);
        let collapsed_leader = leader
            && found.as_ref().is_some_and(|(_, item)| {
                let look = crate::models::room_event_look(
                    item.kind(),
                    item.tech_group_count(),
                    item.tech_expanded(),
                );
                look.arrow && !look.line
            });
        if found.is_some() && !collapsed_leader {
            return found;
        }
        let revealed = self
            .imp()
            .log
            .get()
            .is_some_and(|log| log.reveal_event(event_id));
        if !revealed {
            return found;
        }
        self.after_log_updated(crate::models::BatchShape::full());
        self.loaded_event(event_id)
    }

    pub(crate) fn hidden_kind(&self, event_id: &str) -> Option<ItemKind> {
        let (_, row) = self.imp().log.get()?.row_of(event_id)?;
        self.loaded_event(event_id).is_none().then(|| row.kind())
    }

    pub(crate) fn loaded_event_near(
        &self,
        event_id: &str,
        hint: Option<u32>,
    ) -> Option<(u32, TimelineItemObject)> {
        let model = self.imp().timeline_list.model()?;
        let at = |position: u32| {
            model
                .item(position)
                .and_downcast::<TimelineItemObject>()
                .filter(|item| item.has_event_id(event_id))
                .map(|item| (position, item))
        };
        hint.and_then(at)
            .or_else(|| (0..model.n_items()).find_map(at))
    }

    pub(crate) fn scroll_to_read_marker(&self) -> bool {
        let list = &self.imp().timeline_list;
        let Some(model) = list.model() else {
            return false;
        };
        for position in 0..model.n_items() {
            if let Some(item) = model.item(position).and_downcast::<TimelineItemObject>() {
                if item.kind() == ItemKind::UnreadDivider {
                    list.scroll_to(position, gtk::ListScrollFlags::FOCUS, None);
                    return true;
                }
            }
        }
        false
    }

    pub(super) fn start_reage_timer(&self) {
        self.stop_reage_timer();
        let source = glib::timeout_add_seconds_local(
            60,
            glib::clone!(
                #[weak(rename_to = view)]
                self,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    if view.on_screen() {
                        view.reage_now();
                    }
                    glib::ControlFlow::Continue
                }
            ),
        );
        self.imp().reage_timer.replace(Some(source));
    }

    pub(super) fn reage_now(&self) {
        let now = crate::support::time::now_ms();
        for log in [self.imp().log.get(), self.imp().earlier.log.get()]
            .into_iter()
            .flatten()
        {
            log.reage(now);
        }
    }

    pub(super) fn stop_reage_timer(&self) {
        if let Some(source) = self.imp().reage_timer.take() {
            source.remove();
        }
    }
}

pub(super) fn is_composer_visible(page: Option<&str>) -> bool {
    matches!(page, Some("chat" | "no-content"))
}

pub(super) fn jump_target(upper: f64, page_size: f64) -> f64 {
    (upper - page_size).max(0.0)
}

/// A tail append or annotation-only `Set`s change nothing the filter reads. Other `Set`s can change
/// visibility both ways.
pub(super) fn filter_change(
    shape: crate::models::BatchShape,
    tech_changed: bool,
) -> Option<gtk::FilterChange> {
    if tech_changed {
        return Some(gtk::FilterChange::Different);
    }
    if shape.pure_append || (!shape.structural && !shape.mask.visibility()) {
        return None;
    }
    Some(gtk::FilterChange::Different)
}

pub(super) fn counts_as_content(kind: ItemKind) -> bool {
    !matches!(
        kind,
        ItemKind::DateDivider | ItemKind::TimelineStart | ItemKind::UnreadDivider
    )
}

pub(super) fn at_bottom_value(value: f64, page_size: f64, upper: f64) -> bool {
    (value + page_size - upper).abs() < 0.0001
}

pub(super) fn pushes_to_end(auto_scrolling: bool, at_bottom: bool) -> bool {
    auto_scrolling && !at_bottom
}

pub(super) fn scroll_stalled(guarded: bool, before: f64, now: f64) -> bool {
    guarded && (now - before).abs() < 1.0
}

pub(super) fn should_paginate(
    auto_scrolling: bool,
    value: f64,
    upper: f64,
    page_size: f64,
) -> bool {
    !auto_scrolling && value < PAGINATE_THRESHOLD && upper > page_size
}

pub(super) fn pushed_back<T>(diffs: &[matrix_sdk_ui::eyeball_im::VectorDiff<T>]) -> usize {
    use matrix_sdk_ui::eyeball_im::VectorDiff;
    diffs
        .iter()
        .map(|diff| match diff {
            VectorDiff::PushBack { .. } => 1,
            VectorDiff::Append { values } => values.len(),
            _ => 0,
        })
        .sum()
}

pub(super) fn has_new_content(rows: impl IntoIterator<Item = (ItemKind, bool)>) -> bool {
    rows.into_iter()
        .any(|(kind, shown)| shown && counts_as_content(kind))
}

pub(super) const MEDIA_KEEP_MARGIN: u32 = 150;

pub(super) fn media_keep_range(total: u32, low: u32, high: u32) -> std::ops::Range<u32> {
    low.saturating_sub(MEDIA_KEEP_MARGIN)..high.saturating_add(MEDIA_KEEP_MARGIN).min(total)
}

pub(super) fn media_keep_items(
    shown: &gio::ListModel,
    low: u32,
    high: u32,
) -> Option<std::collections::HashSet<TimelineItemObject>> {
    let total = shown.n_items();
    if total <= MEDIA_KEEP_MARGIN * 2 {
        return None;
    }
    let keep = media_keep_range(total, low, high)
        .filter_map(|position| shown.item(position).and_downcast::<TimelineItemObject>())
        .collect();
    Some(keep)
}

pub(super) fn reclock_on_clock_change(view: &ChatView) {
    crate::application::listen(
        view,
        crate::application::Signal::Clock,
        weak!(view, move || {
            if let Some(log) = view.imp().log.get() {
                log.reclock();
            }
        }),
    );
}

pub(super) fn recolor_on_look_change(view: &ChatView) {
    crate::application::listen(
        view,
        crate::application::Signal::Look,
        weak!(view, move || view.apply_settings_update(
            crate::settings::ChatUpdates {
                colors: true,
                ..Default::default()
            }
        )),
    );
}

pub(super) fn rebind_on_media_settings(view: &ChatView) {
    crate::application::listen(
        view,
        crate::application::Signal::MediaPreview,
        weak!(view, move || view
            .imp()
            .timeline_list
            .set_factory(Some(&row_factory(&view)))),
    );
}

pub(super) fn row_factory(view: &ChatView) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();

    factory.connect_setup(weak!(view, move |_, item| {
        let row = ChatRow::default();
        row.set_direct_room(
            view.imp()
                .room
                .borrow()
                .as_ref()
                .is_some_and(RoomObject::is_direct),
            view.imp().avatar_zoom.get(),
        );
        row.set_action_handler(glib::clone!(
            #[weak]
            view,
            move |action| view.handle_row_action(action)
        ));
        let item = list_item(item);
        row.set_list_item(item);
        item.set_child(Some(&row));
    }));
    factory.connect_bind(weak!(view, move |_, item| {
        let item = list_item(item);
        if let (Some(row), Some(timeline_item)) = (
            item.child().and_downcast::<ChatRow>(),
            item.item().and_downcast::<TimelineItemObject>(),
        ) {
            let room = view.room_of_row(&timeline_item);
            row.imp().in_thread.set(view.imp().is_thread.get());
            row.bind_item(&timeline_item, room);
            view.mark_landed(&row, &timeline_item);
            view.note_bound_row(item.position());
        }
    }));
    factory.connect_unbind(|_, item| {
        let item = list_item(item);
        if let (Some(row), Some(timeline_item)) = (
            item.child().and_downcast::<ChatRow>(),
            item.item().and_downcast::<TimelineItemObject>(),
        ) {
            row.unbind_item(&timeline_item);
            super::place::return_place::unmark_landed(&row);
        }
    });

    factory
}

fn hidden_room_events(
    rows: impl Iterator<Item = (ItemKind, u8, String, String)>,
    open: bool,
    choices: crate::models::RoomEventChoices,
) -> Vec<(String, String)> {
    rows.filter(|(kind, class, text, _)| {
        matches!(kind, ItemKind::State | ItemKind::Technical)
            && !text.is_empty()
            && !crate::models::row_visible(*kind, *class, open, choices)
    })
    .map(|(_, _, text, time)| (text, time))
    .collect()
}

fn typing_template(count: usize) -> String {
    match count {
        0 => String::new(),
        1 => gettext("{a} is typing…"),
        2 => gettext("{a} and {b} are typing…"),
        _ => crate::support::i18n::ngettext(
            "{a}, {b} and {n} other are typing…",
            "{a}, {b} and {n} others are typing…",
            count - 2,
        ),
    }
}

pub(super) fn typing_pieces(count: usize) -> (String, String, String) {
    let template = typing_template(count);
    let (head, rest) = template.split_once("{a}").unwrap_or(("", &template));
    let (middle, tail) = rest.split_once("{b}").unwrap_or(("", rest));
    (head.to_owned(), middle.to_owned(), tail.to_owned())
}

pub(super) fn typing_text(names: &[String]) -> String {
    if names.is_empty() {
        return String::new();
    }
    let (head, middle, tail) = typing_pieces(names.len());
    let mut phrase = head;
    phrase.push_str(&names[0]);
    if let Some(second) = names.get(1) {
        phrase.push_str(&middle);
        phrase.push_str(second);
    }
    phrase.push_str(&tail);
    phrase
}

pub(super) fn arrival_wording(sender: &str, body: &str, action: bool) -> String {
    let sender = sender.trim();
    let body = body.trim();
    if action && !sender.is_empty() {
        return crate::domain::action::action_text(sender, body)
            .trim_end()
            .to_owned();
    }
    match (sender.is_empty(), body.is_empty()) {
        (true, true) => String::new(),
        (true, false) => body.to_owned(),
        (false, true) => sender.to_owned(),
        (false, false) => format!("{sender}: {body}"),
    }
}

#[cfg(test)]
mod room_event_tests {
    use super::hidden_room_events;
    use crate::models::{ItemKind, RoomEventChoices};

    const NONE: u8 = 0;
    const JOINED: u8 = 1;
    const LEFT: u8 = 2;
    const PROFILE: u8 = 5;

    #[test]
    fn only_hidden_room_events_listed() {
        let row = |kind, class, text: &str| (kind, class, text.to_owned(), "12:00".to_owned());
        let rows = || {
            [
                row(ItemKind::Technical, JOINED, "Ana joined"),
                row(ItemKind::Technical, LEFT, "Bo left"),
                row(ItemKind::State, NONE, "The topic changed"),
                row(ItemKind::Message, NONE, "hello"),
                row(ItemKind::Technical, PROFILE, ""),
            ]
            .into_iter()
        };
        let joins = RoomEventChoices {
            joins: true,
            ..RoomEventChoices::default()
        };
        assert_eq!(
            hidden_room_events(rows(), false, joins),
            vec![("Bo left".to_owned(), "12:00".to_owned())]
        );
        assert!(
            hidden_room_events(rows(), true, joins).is_empty(),
            "open room hides none"
        );
    }
}
