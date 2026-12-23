use gettextrs::gettext;
use std::collections::HashMap;

use super::*;

// This resolves on each call, so a regroup after a link uses the new result.
fn identity_key_of(room_id: &str, obj: &TimelineItemObject) -> String {
    crate::identity::index::resolve(room_id, &obj.sender_id()).0
}

#[derive(Debug)]
pub(crate) struct TimelineLog {
    store: gtk::gio::ListStore,
    tech_dirty_from: std::cell::Cell<u32>,
    tech_applied: std::cell::Cell<Option<(bool, RoomEventChoices)>>,
    // Keys of every row of each expanded run. A run whose leader is hidden stays expanded through
    // its other rows.
    expanded_runs: std::cell::RefCell<std::collections::HashSet<String>>,
    // Leaders of runs left collapsed. Such a run stays collapsed even if it contains an expanded
    // row.
    collapsed_leaders: std::cell::RefCell<std::collections::HashSet<String>>,
    room_id: std::cell::RefCell<String>,
    has_polls: std::cell::Cell<bool>,
    fetched_votes: std::cell::RefCell<HashMap<String, Vec<super::PollRelation>>>,
    asked_polls: std::cell::RefCell<std::collections::HashSet<String>>,
    earlier: std::cell::Cell<bool>,
    divider: std::cell::Cell<bool>,
}

impl Default for TimelineLog {
    fn default() -> Self {
        Self::new()
    }
}

impl TimelineLog {
    pub(crate) fn new() -> Self {
        Self {
            store: gtk::gio::ListStore::new::<TimelineItemObject>(),
            tech_dirty_from: std::cell::Cell::new(0),
            tech_applied: std::cell::Cell::new(None),
            expanded_runs: std::cell::RefCell::default(),
            collapsed_leaders: std::cell::RefCell::default(),
            room_id: std::cell::RefCell::new(String::new()),
            has_polls: std::cell::Cell::new(false),
            fetched_votes: std::cell::RefCell::default(),
            asked_polls: std::cell::RefCell::default(),
            earlier: std::cell::Cell::new(false),
            divider: std::cell::Cell::new(false),
        }
    }

    pub(crate) fn new_earlier() -> Self {
        let log = Self::new();
        log.earlier.set(true);
        log
    }

    pub(crate) fn set_divider(&self, divider: bool) {
        self.divider.set(divider);
        self.mark_divider();
    }

    // A diff can rebuild the start row, so every batch calls this again.
    fn mark_divider(&self) {
        let Some(start) = self
            .store
            .item(0)
            .and_downcast::<TimelineItemObject>()
            .filter(|obj| obj.kind() == ItemKind::TimelineStart)
        else {
            return;
        };
        let divider = self.divider.get();
        // An update of the row rewrites the start text, so check the text too.
        let text = if divider {
            gettext("The room was upgraded here")
        } else {
            gettext("Beginning of the conversation")
        };
        if start.upgrade_divider() == divider && start.timestamp() == text {
            return;
        }
        start.set_upgrade_divider(divider);
        start.set_timestamp(text);
        start.set_revision(start.revision().wrapping_add(1));
    }

    pub(crate) fn set_room_id(&self, room_id: &str) {
        self.room_id.replace(room_id.to_owned());
    }

    pub(crate) fn regroup(&self) {
        self.recompute_grouping(0);
        // Receipt avatars collapse by user, and nothing else triggers their render.
        for i in 0..self.store.n_items() {
            if let Some(obj) = self.store.item(i).and_downcast::<TimelineItemObject>() {
                obj.set_receipts_revision(obj.receipts_revision().wrapping_add(1));
            }
        }
    }

    pub(crate) fn model(&self) -> gtk::gio::ListStore {
        self.store.clone()
    }

    pub(crate) fn reached_start(&self) -> bool {
        self.store
            .item(0)
            .and_downcast::<TimelineItemObject>()
            .is_some_and(|obj| obj.kind() == ItemKind::TimelineStart)
    }

    pub(crate) fn oldest_timestamp_ms(&self) -> u64 {
        self.store
            .iter::<TimelineItemObject>()
            .filter_map(Result::ok)
            .map(|item| item.timestamp_ms())
            .find(|ms| *ms > 0)
            .unwrap_or(0)
    }

    pub(crate) fn len(&self) -> u32 {
        self.store.n_items()
    }

    pub(crate) fn recompute_tech_groups(&self, open: bool, choices: RoomEventChoices) -> bool {
        let n = self.store.n_items();
        let applied = Some((open, choices));
        let toggle_flipped = self.tech_applied.replace(applied) != applied;
        let mut from = if toggle_flipped {
            0
        } else {
            self.tech_dirty_from.get().min(n)
        };
        self.tech_dirty_from.set(u32::MAX);
        // The dirty row can be inside a run, so walk left past filtered rows to the leader.
        while from > 0
            && self
                .store
                .item(from - 1)
                .and_downcast::<TimelineItemObject>()
                .is_some_and(|obj| !ends_a_run(&obj, open, choices))
        {
            from -= 1;
        }
        if from >= n {
            return false;
        }
        let objects: Vec<TimelineItemObject> = (from..n)
            .filter_map(|i| self.store.item(i).and_downcast::<TimelineItemObject>())
            .collect();
        let kinds: Vec<ItemKind> = objects.iter().map(TimelineItemObject::kind).collect();
        let classes: Vec<u8> = objects
            .iter()
            .map(TimelineItemObject::room_event_class)
            .collect();
        let places = {
            let (anchors, collapsed) =
                (self.expanded_runs.borrow(), self.collapsed_leaders.borrow());
            let mark = |at: usize| {
                if anchors.is_empty() || kinds[at] != ItemKind::Technical {
                    return super::summary::RunMark::default();
                }
                let key = objects[at].unique_key();
                let held = |set: &std::collections::HashSet<String>| {
                    key.as_ref().is_some_and(|key| set.contains(key))
                };
                super::summary::RunMark {
                    anchor: held(&anchors),
                    collapsed_leader: held(&collapsed),
                }
            };
            let subjects: Vec<String> =
                objects.iter().map(TimelineItemObject::subject_id).collect();
            super::summary::collapse_places(&kinds, &classes, &subjects, open, choices, mark)
        };
        if !open {
            self.note_collapsed_leaders(&objects, &places);
        }
        let mut any_changed = false;
        for (obj, place) in objects.iter().zip(places) {
            if apply_place(obj, place) {
                obj.set_revision(obj.revision().wrapping_add(1));
                any_changed = true;
            }
        }
        any_changed
    }

    fn note_collapsed_leaders(
        &self,
        objects: &[TimelineItemObject],
        places: &[super::summary::RunPlace],
    ) {
        let mut collapsed = self.collapsed_leaders.borrow_mut();
        for (obj, place) in objects.iter().zip(places) {
            let Some(key) = obj.unique_key() else {
                continue;
            };
            if place.expanded {
                collapsed.remove(&key);
            } else if place.count > 0 {
                collapsed.insert(key);
            }
        }
    }

    fn expand_keys(&self, keys: &[String]) {
        let mut collapsed = self.collapsed_leaders.borrow_mut();
        let mut anchors = self.expanded_runs.borrow_mut();
        for key in keys {
            collapsed.remove(key);
            anchors.insert(key.clone());
        }
    }

    pub(crate) fn toggle_run(&self, leader_key: &str) {
        let Some((open, choices)) = self.tech_applied.get() else {
            return;
        };
        let (objects, kinds, classes) = self.store_rows();
        let runs = super::summary::visible_runs(&kinds, &classes, open, choices);
        let Some(run) = runs
            .iter()
            .find(|run| objects[run[0]].unique_key().as_deref() == Some(leader_key))
        else {
            return;
        };
        let keys: Vec<String> = run
            .iter()
            .filter_map(|&at| objects[at].unique_key())
            .collect();
        if objects[run[0]].tech_expanded() {
            let mut anchors = self.expanded_runs.borrow_mut();
            for key in &keys {
                anchors.remove(key);
            }
        } else {
            self.expand_keys(&keys);
        }
        self.tech_applied.set(None);
    }

    pub(crate) fn reveal_event(&self, event_id: &str) -> bool {
        let Some((open, choices)) = self.tech_applied.get() else {
            return false;
        };
        let Some((at, _)) = self.row_of(event_id).filter(|(_, obj)| {
            super::summary::collapse_hides_line(
                obj.tech_collapsed(),
                obj.tech_group_count(),
                obj.tech_expanded(),
            )
        }) else {
            return false;
        };
        let (objects, kinds, classes) = self.store_rows();
        let Some(run) = super::summary::run_holding(&kinds, &classes, open, choices, at) else {
            return false;
        };
        let keys: Vec<String> = run
            .iter()
            .filter_map(|&at| objects[at].unique_key())
            .collect();
        self.expand_keys(&keys);
        self.tech_applied.set(None);
        true
    }

    /// Between [`Self::reveal_event`] and the next collapse the run counts as shown, so this
    /// returns `at`.
    pub(crate) fn collapsed_leader(&self, at: usize) -> Option<usize> {
        let Some((open, choices)) = self.tech_applied.get() else {
            return Some(at);
        };
        let (objects, kinds, classes) = self.store_rows();
        super::summary::collapsed_leader(&kinds, &classes, open, choices, at, |leader| {
            objects
                .get(leader)
                .is_some_and(TimelineItemObject::tech_expanded)
        })
    }

    pub(crate) fn row_of(&self, event_id: &str) -> Option<(usize, TimelineItemObject)> {
        crate::support::list_model::items::<TimelineItemObject>(&self.store)
            .enumerate()
            .find(|(_, obj)| obj.has_event_id(event_id))
    }

    fn store_rows(&self) -> (Vec<TimelineItemObject>, Vec<ItemKind>, Vec<u8>) {
        let objects: Vec<TimelineItemObject> =
            crate::support::list_model::items::<TimelineItemObject>(&self.store).collect();
        let kinds = objects.iter().map(TimelineItemObject::kind).collect();
        let classes = objects
            .iter()
            .map(TimelineItemObject::room_event_class)
            .collect();
        (objects, kinds, classes)
    }

    pub(crate) fn apply(
        &self,
        diffs: Vec<matrix_sdk_ui::eyeball_im::VectorDiff<Arc<TimelineItem>>>,
    ) -> super::BatchShape {
        use matrix_sdk_ui::eyeball_im::VectorDiff;
        // The SDK swaps a local echo as a removal plus an insert, and a removal at the tail moves
        // the scroll anchor.
        let diffs = super::minimize_diffs(diffs, self.store.n_items() as usize);
        let facts = BatchFacts::of(&diffs, self.store.n_items());
        let touched = std::cell::Cell::new(super::ChangeMask::default());
        let earlier = self.earlier.get();
        let mut build = |item: Arc<TimelineItem>| {
            let obj = TimelineItemObject::new(&item);
            obj.set_earlier(earlier);
            self.note_poll(&obj);
            obj.upcast()
        };
        let mut update = |obj: &glib::Object, item: Arc<TimelineItem>| {
            if let Some(obj) = obj.downcast_ref::<TimelineItemObject>() {
                let mask = obj.update(&item);
                touched.set(touched.get().merge(mask));
                self.note_poll(obj);
            }
        };
        for diff in diffs {
            match diff {
                VectorDiff::Reset { values } => crate::models::reduce::reset_keyed(
                    &self.store,
                    values.into_iter().collect(),
                    |item| item.unique_id().0.clone(),
                    |obj| {
                        obj.downcast_ref::<TimelineItemObject>()
                            .and_then(TimelineItemObject::unique_key)
                    },
                    &mut build,
                    &mut update,
                ),
                other => reduce_in_place(&self.store, vec![other], &mut build, &mut update),
            }
        }
        let mask = touched.get();
        self.hand_out_poll_votes();
        if facts.pure_append {
            self.mark_fresh(facts.first_new);
        }
        let from = facts.grouping_from(mask);
        self.recompute_grouping(from);
        let tech_from = if facts.tail_removed {
            from.min(self.store.n_items())
        } else {
            from
        };
        self.tech_dirty_from
            .set(self.tech_dirty_from.get().min(tech_from));
        if self.divider.get() {
            self.mark_divider();
        }
        super::BatchShape {
            pure_append: facts.pure_append,
            structural: facts.structural,
            mask,
        }
    }

    // Your own echo gets no entrance animation. It would fight the scroll pin.
    fn mark_fresh(&self, first_new: u32) {
        for i in first_new..self.store.n_items() {
            if let Some(obj) = self.store.item(i).and_downcast::<TimelineItemObject>() {
                if obj.kind() == ItemKind::Message && !obj.is_own() {
                    obj.set_fresh(true);
                }
            }
        }
    }

    fn note_poll(&self, obj: &TimelineItemObject) {
        let relation = obj.poll_relation();
        if obj.kind() == ItemKind::Poll || relation.is_some() {
            self.has_polls.set(true);
        }
        // Only a fetch knows a sender's power level, so a new end requests its poll's relations
        // again.
        if let Some(rel) = relation.filter(|rel| rel.kind == super::stable_poll::RelationKind::End)
        {
            self.asked_polls.borrow_mut().remove(&rel.poll_id);
        }
    }

    // The SDK combines only unstable votes, and only on an unstable start.
    fn hand_out_poll_votes(&self) {
        if !self.has_polls.get() {
            return;
        }
        let mut relations: HashMap<String, Vec<super::PollRelation>> = HashMap::new();
        let mut polls = Vec::new();
        for i in 0..self.store.n_items() {
            let Some(obj) = self.store.item(i).and_downcast::<TimelineItemObject>() else {
                continue;
            };
            if obj.kind() == ItemKind::Poll {
                polls.push(obj);
            } else if let Some(relation) = obj.poll_relation() {
                relations
                    .entry(relation.poll_id.clone())
                    .or_default()
                    .push(relation);
            }
        }
        for poll in polls {
            let id = poll.event_id();
            let mut votes = relations.remove(&id).unwrap_or_default();
            // The borrow ends before the revision notifies a row.
            if let Some(more) = self.fetched_votes.borrow().get(&id) {
                votes.extend(more.iter().cloned());
            }
            if poll.set_poll_votes(votes) {
                poll.set_revision(poll.revision().wrapping_add(1));
            }
        }
    }

    pub(crate) fn take_polls_to_fetch(&self) -> Vec<String> {
        if !self.has_polls.get() {
            return Vec::new();
        }
        let mut asked = self.asked_polls.borrow_mut();
        let mut ids = Vec::new();
        for i in 0..self.store.n_items() {
            let Some(obj) = self.store.item(i).and_downcast::<TimelineItemObject>() else {
                continue;
            };
            if obj.kind() != ItemKind::Poll || !obj.poll().is_some_and(|poll| poll.stable) {
                continue;
            }
            let id = obj.event_id();
            if id.starts_with('$') && asked.insert(id.clone()) {
                ids.push(id);
            }
        }
        ids
    }

    pub(crate) fn add_fetched_relations(
        &self,
        poll_id: &str,
        events: &[crate::matrix::FetchedRelation],
    ) {
        let relations: Vec<super::PollRelation> = events
            .iter()
            .filter_map(|event| {
                super::stable_poll::fetched(&event.raw, poll_id, event.encrypted, event.may_redact)
            })
            .collect();
        self.fetched_votes
            .borrow_mut()
            .insert(poll_id.to_owned(), relations);
        self.hand_out_poll_votes();
    }

    fn recompute_grouping(&self, from: u32) {
        let n = self.store.n_items();
        if from >= n {
            return;
        }
        let seed = (0..from)
            .rev()
            .filter_map(|i| self.store.item(i).and_downcast::<TimelineItemObject>())
            .find(|obj| obj.kind() != ItemKind::Other);
        let seed_message = seed.as_ref().filter(|obj| obj.kind() == ItemKind::Message);
        let room_id = self.room_id.borrow().clone();
        let mut above: Option<(String, String)> =
            seed_message.map(|obj| (identity_key_of(&room_id, obj), obj.sender_id()));
        let anchor = (0..from)
            .rev()
            .filter_map(|i| self.store.item(i).and_downcast::<TimelineItemObject>())
            .find(|obj| matches!(obj.kind(), ItemKind::Message | ItemKind::DateDivider));
        let mut prev_message_ms: Option<u64> = anchor
            .as_ref()
            .filter(|obj| obj.kind() == ItemKind::Message)
            .map(TimelineItemObject::timestamp_ms);
        let mut divider_since_prev = anchor
            .as_ref()
            .is_none_or(|obj| obj.kind() == ItemKind::DateDivider);
        for i in from..n {
            let Some(obj) = self.store.item(i).and_downcast::<TimelineItemObject>() else {
                continue;
            };
            let kind = obj.kind();
            if kind == ItemKind::Other {
                continue;
            }
            if kind == ItemKind::DateDivider {
                divider_since_prev = true;
            }
            let is_message = kind == ItemKind::Message;
            let (key, mark) = crate::identity::index::resolve(&room_id, &obj.sender_id());
            let mut moved = sync_field(&obj.identity_key(), &key, |k| {
                obj.set_identity_key(k.as_str());
            });
            moved |= sync_field(&obj.account_tag(), &mark, |m| {
                obj.set_account_tag(m.as_str());
            });
            let sender_id = obj.sender_id();
            let grouped = is_message
                && crate::identity::continues_run(
                    above
                        .as_ref()
                        .map(|(key, sender)| (key.as_str(), sender.as_str())),
                    &key,
                    &sender_id,
                );
            moved |= sync_field(&obj.grouped(), &grouped, |g| obj.set_grouped(*g));
            if is_message {
                let gap = gap_for(divider_since_prev, prev_message_ms, obj.timestamp_ms());
                moved |= sync_field(&obj.gap_before(), &gap, |g| {
                    obj.set_gap_before(g.as_str());
                });
                prev_message_ms = Some(obj.timestamp_ms());
                divider_since_prev = false;
            }
            if moved {
                obj.set_revision(obj.revision().wrapping_add(1));
            }
            above = is_message.then_some((key, sender_id));
        }
    }

    pub(crate) fn reage(&self, now_ms: u64) {
        for i in 0..self.store.n_items() {
            let Some(obj) = self.store.item(i).and_downcast::<TimelineItemObject>() else {
                continue;
            };
            if obj.kind() != ItemKind::Message {
                continue;
            }
            let age = crate::support::time::age_ms(now_ms, obj.timestamp_ms());
            let rel = crate::support::time::relative_age(age);
            if obj.relative_age() != rel {
                obj.set_relative_age(rel);
            }
            let stalled = super::mapping::send_has_stalled(obj.send_status(), age.unwrap_or(0))
                && !super::upload::is_uploading(obj.upload_permille());
            if stalled != obj.send_stalled() {
                obj.set_send_stalled(stalled);
            }
        }
    }

    pub(crate) fn reclock(&self) {
        let format = crate::support::time::hour_minute();
        for i in 0..self.store.n_items() {
            let Some(obj) = self.store.item(i).and_downcast::<TimelineItemObject>() else {
                continue;
            };
            let ms = obj.timestamp_ms();
            if ms == 0 {
                continue;
            }
            let time = crate::support::time::format_ms(ms, format);
            if obj.timestamp() != time {
                obj.set_timestamp(time);
                obj.set_revision(obj.revision().wrapping_add(1));
            }
        }
    }

    pub(crate) fn recolor(&self) {
        for item in self.store.iter::<TimelineItemObject>().flatten() {
            item.recolor();
        }
    }

    pub(crate) fn utd_session_ids(&self) -> Vec<String> {
        let n = self.store.n_items();
        dedup_utd_sessions((0..n).filter_map(|i| {
            self.store
                .item(i)
                .and_downcast::<TimelineItemObject>()
                .map(|obj| (obj.kind(), obj.utd_session_id()))
        }))
    }

    pub(crate) fn unloaded_media_items(&self) -> Vec<TimelineItemObject> {
        crate::support::list_model::items::<TimelineItemObject>(&self.store)
            .filter(|item| item.media_failed() || item.media_deferred())
            .collect()
    }

    /// Matches by identity, as a row's store index isn't its position in the view's filtered
    /// list.
    pub(crate) fn release_media_except(
        &self,
        keep: &std::collections::HashSet<TimelineItemObject>,
    ) -> usize {
        crate::support::list_model::items::<TimelineItemObject>(&self.store)
            .filter(|item| !keep.contains(item))
            .filter(TimelineItemObject::release_far_media)
            .count()
    }

    pub(crate) fn clear(&self) {
        self.store.remove_all();
        self.tech_dirty_from.set(0);
        self.expanded_runs.borrow_mut().clear();
        self.collapsed_leaders.borrow_mut().clear();
        self.fetched_votes.borrow_mut().clear();
        self.asked_polls.borrow_mut().clear();
        self.has_polls.set(false);
        self.divider.set(false);
    }
}

fn ends_a_run(obj: &TimelineItemObject, open: bool, choices: RoomEventChoices) -> bool {
    let kind = obj.kind();
    kind != ItemKind::Technical && row_visible(kind, obj.room_event_class(), open, choices)
}

fn apply_place(obj: &TimelineItemObject, place: super::summary::RunPlace) -> bool {
    let mut changed = false;
    if obj.tech_group_count() != place.count {
        obj.set_tech_group_count(place.count);
        changed = true;
    }
    if obj.tech_group_summary() != place.summary {
        obj.set_tech_group_summary(place.summary);
        changed = true;
    }
    if obj.tech_expanded() != place.expanded {
        obj.set_tech_expanded(place.expanded);
        changed = true;
    }
    if obj.tech_open() != place.open {
        obj.set_tech_open(place.open);
        changed = true;
    }
    if obj.tech_collapsed() != place.collapsed {
        obj.set_tech_collapsed(place.collapsed);
        changed = true;
    }
    changed
}

// A `Set` can change `kind` (a UTD row decrypts).
fn min_touched_index<T: Clone>(
    diffs: &[matrix_sdk_ui::eyeball_im::VectorDiff<T>],
    len: usize,
) -> Option<usize> {
    use matrix_sdk_ui::eyeball_im::VectorDiff;
    let mut len = len;
    diffs
        .iter()
        .filter_map(|d| {
            let (touched, after) = match d {
                VectorDiff::Set { index, .. } => (Some(*index), len),
                VectorDiff::Remove { index } => (Some(*index), len.saturating_sub(1)),
                VectorDiff::Insert { index, .. } => (Some(*index), len + 1),
                VectorDiff::PushFront { .. } => (Some(0), len + 1),
                VectorDiff::PopFront => (Some(0), len.saturating_sub(1)),
                VectorDiff::Clear => (Some(0), 0),
                VectorDiff::Reset { values } => (Some(0), values.len()),
                VectorDiff::Truncate { length } => (Some(*length), *length),
                VectorDiff::PushBack { .. } => (Some(len), len + 1),
                VectorDiff::Append { values } => (Some(len), len + values.len()),
                VectorDiff::PopBack => (None, len.saturating_sub(1)),
            };
            len = after;
            touched
        })
        .min()
}

struct BatchFacts {
    structural: bool,
    pure_append: bool,
    // A tail removal, which `min_touched_index` doesn't report, shortens a technical run.
    tail_removed: bool,
    first_new: u32,
    min_touched: Option<usize>,
}

impl BatchFacts {
    fn of<T: Clone>(diffs: &[matrix_sdk_ui::eyeball_im::VectorDiff<T>], n_items: u32) -> Self {
        use matrix_sdk_ui::eyeball_im::VectorDiff;
        let pure_append = !diffs.is_empty()
            && diffs
                .iter()
                .all(|d| matches!(d, VectorDiff::PushBack { .. } | VectorDiff::Append { .. }));
        Self {
            structural: diffs
                .iter()
                .any(|diff| !matches!(diff, VectorDiff::Set { .. })),
            pure_append,
            tail_removed: diffs
                .iter()
                .any(|d| matches!(d, VectorDiff::PopBack | VectorDiff::Truncate { .. })),
            first_new: if pure_append { n_items } else { u32::MAX },
            min_touched: min_touched_index(diffs, n_items as usize),
        }
    }

    fn grouping_from(&self, mask: super::ChangeMask) -> u32 {
        if self.pure_append {
            self.first_new
        } else if !self.structural && !mask.structural() {
            u32::MAX
        } else {
            self.min_touched
                .map_or(u32::MAX, |i| u32::try_from(i).unwrap_or(u32::MAX))
        }
    }
}

fn sync_field<T: PartialEq>(current: &T, new: &T, set: impl FnOnce(&T)) -> bool {
    if current == new {
        return false;
    }
    set(new);
    true
}

fn gap_for(divider_since_prev: bool, prev_ms: Option<u64>, ts_ms: u64) -> String {
    if divider_since_prev {
        return String::new();
    }
    prev_ms
        .and_then(|prev| crate::support::time::gap_label(prev, ts_ms))
        .unwrap_or_default()
}

fn dedup_utd_sessions(items: impl Iterator<Item = (ItemKind, String)>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (kind, session_id) in items {
        if kind == ItemKind::UnableToDecrypt
            && !session_id.is_empty()
            && seen.insert(session_id.clone())
        {
            out.push(session_id);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::{changed_facets, ChangeMask, Facets};
    use super::{
        dedup_utd_sessions, gap_for, min_touched_index, sync_field, BatchFacts, TimelineLog,
    };
    use crate::models::{ItemKind, TimelineItemObject};
    use matrix_sdk_ui::eyeball_im::VectorDiff;

    #[test]
    fn without_collapse_maps_to_self() {
        let log = TimelineLog::new();
        for event_id in [
            "$msg:example.org",
            "$join:example.org",
            "$after:example.org",
        ] {
            let item: TimelineItemObject = glib::Object::new();
            item.set_event_id(event_id);
            log.model().append(&item);
        }
        assert_eq!(log.collapsed_leader(1), Some(1));
    }

    #[test]
    fn min_touched_lowest_row() {
        let none: [VectorDiff<u8>; 0] = [];
        assert_eq!(min_touched_index(&none, 10), None);
        assert_eq!(min_touched_index(&[VectorDiff::<u8>::PopBack], 10), None);
        assert_eq!(
            min_touched_index(
                &[VectorDiff::<u8>::PopBack, VectorDiff::PushBack { value: 1 }],
                10
            ),
            Some(9)
        );
        assert_eq!(
            min_touched_index(&[VectorDiff::<u8>::Set { index: 7, value: 1 }], 10),
            Some(7)
        );
        assert_eq!(
            min_touched_index(&[VectorDiff::<u8>::PushFront { value: 1 }], 10),
            Some(0)
        );
        assert_eq!(
            min_touched_index(
                &[VectorDiff::<u8>::Reset {
                    values: [1, 2].into_iter().collect()
                }],
                10
            ),
            Some(0)
        );
        assert_eq!(
            min_touched_index(&[VectorDiff::<u8>::Truncate { length: 5 }], 10),
            Some(5)
        );
        assert_eq!(
            min_touched_index(
                &[
                    VectorDiff::<u8>::PushBack { value: 1 },
                    VectorDiff::Remove { index: 9 },
                    VectorDiff::Set { index: 3, value: 2 },
                ],
                10
            ),
            Some(3)
        );
    }

    #[test]
    fn batch_facts_read_shape() {
        let appends = [
            VectorDiff::<u8>::PushBack { value: 1 },
            VectorDiff::Append {
                values: [2].into_iter().collect(),
            },
        ];
        let facts = BatchFacts::of(&appends, 4);
        assert!(facts.pure_append && facts.structural && !facts.tail_removed);
        assert_eq!((facts.first_new, facts.min_touched), (4, Some(4)));
        let mixed = [VectorDiff::<u8>::PushBack { value: 1 }, VectorDiff::PopBack];
        let facts = BatchFacts::of(&mixed, 4);
        assert!(!facts.pure_append && facts.tail_removed);
        assert_eq!(facts.first_new, u32::MAX);
        let none: [VectorDiff<u8>; 0] = [];
        let facts = BatchFacts::of(&none, 4);
        assert!(!facts.pure_append && !facts.structural && facts.min_touched.is_none());
    }

    #[test]
    fn grouping_starts_where_rows_changed() {
        let content = |n| Facets {
            content: n,
            kind: ItemKind::Message,
            receipts: Vec::new(),
            reactions: Vec::new(),
            media: None,
        };
        let edited = changed_facets(&content(1), &content(2));
        let set = [VectorDiff::<u8>::Set { index: 3, value: 1 }];
        let facts = BatchFacts::of(&set, 10);
        assert_eq!(facts.grouping_from(ChangeMask::default()), u32::MAX);
        assert_eq!(facts.grouping_from(edited), 3);
        let push = [VectorDiff::<u8>::PushBack { value: 1 }];
        assert_eq!(BatchFacts::of(&push, 10).grouping_from(edited), 10);
        let pop = [VectorDiff::<u8>::PopBack];
        assert_eq!(BatchFacts::of(&pop, 10).grouping_from(edited), u32::MAX);
    }

    #[test]
    fn sync_field_sets_on_change() {
        let set_to = std::cell::RefCell::new(Vec::new());
        let record = |v: &String| set_to.borrow_mut().push(v.clone());
        assert!(!sync_field(&"a".to_owned(), &"a".to_owned(), record));
        assert!(set_to.borrow().is_empty());
        assert!(sync_field(&"a".to_owned(), &"b".to_owned(), record));
        assert_eq!(*set_to.borrow(), ["b"]);
    }

    #[test]
    fn gap_needs_earlier_message() {
        let three_hours = 3 * 60 * 60 * 1000;
        assert_eq!(gap_for(true, Some(0), three_hours), "");
        assert_eq!(gap_for(false, None, three_hours), "");
        assert_eq!(gap_for(false, Some(0), 60_000), "");
        assert!(!gap_for(false, Some(0), three_hours).is_empty());
    }

    #[test]
    fn dedup_utd_sessions_distinct_only() {
        let utd = ItemKind::UnableToDecrypt;
        let msg = ItemKind::Message;
        let items = [
            (utd, "s1".to_owned()),
            (msg, "ignored".to_owned()), // non-UTD kind: skipped
            (utd, "s2".to_owned()),
            (utd, "s1".to_owned()), // duplicate: skipped
            (utd, String::new()),   // empty id: skipped
        ];
        assert_eq!(
            dedup_utd_sessions(items.into_iter()),
            vec!["s1".to_owned(), "s2".to_owned()]
        );
        assert!(dedup_utd_sessions(std::iter::empty()).is_empty());
    }
}
