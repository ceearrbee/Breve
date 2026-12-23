use gettextrs::gettext;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use adw::prelude::*;
use matrix_sdk::Room;

use super::found::{sort, Found};
use super::model::{browse_span, effective_order, plan, Filters, Plan, Scope};
use super::open::{Stepper, Target};
use super::results::{self, Act, OnAct, Shown};
use super::view::{self, Ui};
use crate::matrix::{BrowseRead, SearchOrder};
use crate::support::generation::Generation;

const DEVICE_PAGE: usize = 100;

const OLDER_STEP: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Question {
    plan: Plan,
    word: String,
    order: SearchOrder,
    user_id: Option<String>,
    // From and To dates of a load by time, see `browse_span`.
    span: Option<(Option<u64>, Option<u64>)>,
    involving: Option<bool>,
}

/// `Some(true)` when room events are the only kind, `Some(false)` with other kinds too, `None`
/// without a picked user or room events.
pub(super) fn involving(filters: &Filters) -> Option<bool> {
    let kinds = &filters.kinds;
    (filters.user_id.is_some() && kinds.room_events)
        .then_some(!(kinds.messages || kinds.media || kinds.files || kinds.links))
}

fn continues(involving: Option<bool>, more: bool, loads: u32) -> bool {
    involving == Some(true) && more && loads < MEMBER_LOADS
}

const MEMBER_LOADS: u32 = 10;

const MEMBER_PAUSE: std::time::Duration = std::time::Duration::from_secs(1);

/// Widget handlers hold it weakly. Closing the dialog frees it and stops the work.
pub(super) struct Session {
    pub(super) ui: Ui,
    pub(super) target: Target,
    room_name: String,
    encrypted: bool,
    earlier: std::sync::Arc<tokio::sync::OnceCell<Room>>,
    pinned: HashSet<String>,
    device: RefCell<Option<Vec<Found>>>,
    loaded: RefCell<Vec<Found>>,
    hits: RefCell<Vec<crate::matrix::SearchHit>>,
    busy: Cell<bool>,
    next: RefCell<Option<String>>,
    browse_read: RefCell<BrowseRead>,
    from_newest: Cell<bool>,
    device_limit: Cell<usize>,
    asked: RefCell<Option<Question>>,
    shown: Rc<Shown>,
    round: Generation,
    work: RefCell<Option<tokio::task::AbortHandle>>,
    older_running: Cell<bool>,
    stepper: Rc<Stepper>,
    /// A read that stops late writes into the old counters.
    pub(super) scan: RefCell<std::sync::Arc<crate::matrix::search_progress::ScanProgress>>,
    member_loads: Cell<u32>,
    pub(super) stopped: Cell<bool>,
    pub(super) continuing: Cell<bool>,
    pub(super) last_status: Cell<(usize, bool)>,
    pub(super) progress_timer: RefCell<Option<glib::SourceId>>,
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(work) = self.work.take() {
            work.abort();
        }
        if let Some(timer) = self.progress_timer.take() {
            timer.remove();
        }
    }
}

impl Session {
    pub(super) fn new(room: &Room, room_name: &str, ui: Ui, target: Target) -> Rc<Self> {
        let encrypted = crate::matrix::known_encryption(&room.encryption_state()) == Some(true);
        let pinned = room
            .pinned_event_ids()
            .unwrap_or_default()
            .iter()
            .map(ToString::to_string)
            .collect();
        let stepper = Stepper::install(&target);
        Rc::new(Self {
            ui,
            target,
            room_name: room_name.to_owned(),
            encrypted,
            earlier: std::sync::Arc::default(),
            pinned,
            device: RefCell::default(),
            loaded: RefCell::default(),
            hits: RefCell::default(),
            busy: Cell::new(false),
            next: RefCell::default(),
            browse_read: RefCell::default(),
            from_newest: Cell::new(false),
            device_limit: Cell::new(DEVICE_PAGE),
            asked: RefCell::default(),
            shown: Rc::default(),
            round: Generation::default(),
            work: RefCell::default(),
            older_running: Cell::new(false),
            stepper,
            scan: RefCell::default(),
            member_loads: Cell::new(0),
            stopped: Cell::new(false),
            continuing: Cell::new(false),
            last_status: Cell::new((0, false)),
            progress_timer: RefCell::default(),
        })
    }

    pub(super) fn room(&self) -> &Room {
        &self.target.room
    }

    fn earlier(&self) -> impl std::future::Future<Output = Option<Room>> + Send + 'static {
        let (earlier, room) = (std::sync::Arc::clone(&self.earlier), self.room().clone());
        async move { held_earlier(&earlier, &room).await }
    }

    pub(super) fn room_name(&self) -> &str {
        &self.room_name
    }

    pub(super) fn scope(&self) -> Scope {
        match self.ui.scope.active_name().as_deref() {
            Some("device") => Scope::ThisDevice,
            _ => Scope::AllHistory,
        }
    }

    fn order(&self) -> SearchOrder {
        match self.ui.sort.selected() {
            1 => SearchOrder::Oldest,
            2 => SearchOrder::BestMatch,
            _ => SearchOrder::Newest,
        }
    }

    fn word(&self) -> String {
        self.ui.entry.text().trim().to_owned()
    }

    fn question(&self) -> Question {
        let word = self.word();
        let plan = plan(self.scope(), !word.is_empty(), self.encrypted);
        Question {
            plan,
            order: effective_order(self.order(), !word.is_empty()),
            // Only the homeserver's history asks for one user. Every other list is filtered here.
            user_id: (plan == Plan::Browse)
                .then(|| self.ui.filters.picked_user_id())
                .flatten(),
            span: browse_span(plan, &self.ui.filters.filters()),
            involving: (plan == Plan::Browse)
                .then(|| involving(&self.ui.filters.filters()))
                .flatten(),
            word,
        }
    }

    pub(super) fn run(self: &Rc<Self>, force: bool) {
        let question = self.question();
        let same = self.asked.borrow().as_ref() == Some(&question);
        let device = question.plan == Plan::Device;
        self.ui.older.set_visible(device);
        self.ui
            .rebuilt
            .set_revealed(device && crate::settings::STORE_REBUILT_NOTICE.get());
        self.ui
            .encrypted
            .set_revealed(question.plan == Plan::EncryptedWords);
        if same && !force {
            self.show();
            return;
        }
        self.asked.replace(Some(question.clone()));
        self.device_limit.set(DEVICE_PAGE);
        self.scan.replace(std::sync::Arc::default());
        self.loaded.borrow_mut().clear();
        self.hits.borrow_mut().clear();
        self.next.replace(None);
        self.browse_read.take();
        self.member_loads.set(0);
        self.stopped.set(false);
        self.set_continuing(false);
        self.round.bump();
        self.stop_work();
        self.busy.set(false);
        self.from_newest.set(false);
        self.ui.more.set_sensitive(true);
        match question.plan {
            Plan::Device if self.device.borrow().is_some() && !force => self.show(),
            Plan::Device => self.read_device(),
            Plan::Browse => self.browse(None),
            Plan::Search => self.search(&question, None),
            Plan::EncryptedWords => {
                self.stepper.set(Vec::new());
                self.ui.list.remove_all();
                self.ui.more.set_visible(false);
                self.set_status(0, false);
                self.ui.stack.set_visible_child_name(view::BLANK);
            }
        }
    }

    pub(super) fn read_device(self: &Rc<Self>) {
        self.ui.stack.set_visible_child_name(view::LOADING);
        let (room, earlier) = (self.room().clone(), self.earlier());
        self.ask(
            async move {
                let earlier = earlier.await;
                let id = earlier.as_ref().map(|room| room.room_id().to_string());
                let mut parts = Vec::new();
                for (room, id) in std::iter::once((room, None)).chain(earlier.zip(Some(id))) {
                    let entries = crate::matrix::read_archive_grouped(&room).await;
                    let events = crate::matrix::read_room_events(&room).await;
                    parts.push((id, entries, events));
                }
                parts
            },
            |session, parts| {
                let mut rows = Vec::new();
                for (earlier_room, entries, events) in parts {
                    let part = entries.into_iter().map(Found::from);
                    rows.extend(part.chain(room_event_rows(&events, true)).map(|row| Found {
                        earlier_room: earlier_room.clone(),
                        ..row
                    }));
                }
                session.device.replace(Some(rows));
                session.show();
            },
        );
    }

    fn browse(self: &Rc<Self>, from: Option<String>) {
        if from.is_none() {
            self.ui.stack.set_visible_child_name(view::LOADING);
            self.browse_read.take();
        }
        let room = self.room().clone();
        let question = self.question();
        let user_id = question
            .user_id
            .and_then(|id| matrix_sdk::ruma::OwnedUserId::try_from(id).ok());
        let who = match (user_id, question.involving) {
            (None, _) => crate::matrix::HistoryWho::Anyone,
            (Some(user), Some(members_only)) => {
                crate::matrix::HistoryWho::Involving { user, members_only }
            }
            (Some(user), None) => crate::matrix::HistoryWho::Sender(user),
        };
        let read = self.browse_read.borrow().clone();
        let (since, until) = question.span.unwrap_or_default();
        let scan = std::sync::Arc::clone(&self.scan.borrow());
        let continued = from.is_some();
        self.ask(
            async move {
                let (from, missed) = match (from, until) {
                    (None, Some(until)) => {
                        let start = crate::matrix::history_token_before(&room, until).await;
                        (start.token, Some(start.missed))
                    }
                    (from, _) => (from, None),
                };
                let page =
                    crate::matrix::browse_history(&room, who, from, read, since, &scan).await;
                (page, missed)
            },
            move |session, (answer, missed)| match answer {
                Ok(page) => {
                    if let Some(missed) = missed {
                        session.from_newest.set(missed);
                    }
                    let mut rows: Vec<Found> = page.entries.into_iter().map(Found::from).collect();
                    for row in &mut rows {
                        row.from_device = false;
                    }
                    rows.extend(room_event_rows(&page.events, false));
                    session.loaded.replace(rows);
                    session.next.replace(page.next);
                    session.browse_read.replace(page.read);
                    session.show();
                    session.continue_members();
                }
                // A failed later page keeps the rows that already arrived, and Show More Results
                // asks again.
                Err(error) if continued => {
                    session.show();
                    crate::support::widgets::toast_near(
                        &session.ui.list,
                        &super::model::browse_failure_text(&error),
                    );
                }
                Err(error) => session.fail(&super::model::browse_failure_text(&error)),
            },
        );
    }

    fn search(self: &Rc<Self>, question: &Question, from: Option<String>) {
        if from.is_none() {
            self.ui.stack.set_visible_child_name(view::LOADING);
            self.loaded.borrow_mut().clear();
            self.hits.borrow_mut().clear();
        }
        let known = from.is_some().then(|| self.earlier.get().cloned());
        let (client, earlier) = (self.room().client(), self.earlier());
        let (room_id, word, order) = (
            self.room().room_id().to_owned(),
            question.word.clone(),
            question.order,
        );
        let seen = u32::try_from(self.hits.borrow().len()).unwrap_or(u32::MAX);
        self.ask(
            async move {
                let earlier = match known {
                    Some(known) => known,
                    None => earlier.await,
                };
                let earlier = earlier.map(|room| room.room_id().to_owned());
                let rooms: Vec<_> = std::iter::once(room_id).chain(earlier).collect();
                crate::matrix::search_messages(&client, &word, &rooms, from, order).await
            },
            move |session, answer| match answer {
                Ok(mut page) => {
                    for hit in &mut page.hits {
                        hit.match_order = hit.match_order.saturating_add(seen);
                    }
                    // A message and its edit can arrive on two pages and are joined here.
                    let hits = crate::matrix::merge_hits(session.hits.take(), page.hits, order);
                    let own = session.room().room_id().as_str();
                    let rows = hits.iter().cloned().map(|hit| Found::of_hit(hit, own));
                    session.loaded.replace(rows.collect());
                    session.hits.replace(hits);
                    session.next.replace(page.next_batch);
                    session.show();
                }
                Err(error) => session.fail(&super::model::failure_text(&error)),
            },
        );
    }

    fn continue_members(self: &Rc<Self>) {
        let question = self.question();
        let more = self.next.borrow().is_some();
        if self.stopped.get() || !continues(question.involving, more, self.member_loads.get()) {
            self.set_continuing(false);
            return;
        }
        self.set_continuing(true);
        self.member_loads.set(self.member_loads.get() + 1);
        let asked = self.asked.borrow().clone();
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(MEMBER_PAUSE, move || {
            let Some(session) = weak.upgrade() else {
                return;
            };
            if session.stopped.get() || session.is_busy() || *session.asked.borrow() != asked {
                return;
            }
            let next = session.next.borrow().clone();
            if next.is_some() {
                session.browse(next);
                session.ui.more.set_sensitive(true);
            }
        });
    }

    pub(super) fn more(self: &Rc<Self>) {
        if self.continuing.get() {
            self.stop();
            return;
        }
        let question = self.question();
        match question.plan {
            Plan::Device => {
                self.device_limit
                    .set(self.device_limit.get().saturating_add(DEVICE_PAGE));
                self.show();
            }
            Plan::Browse => self.browse(self.next.borrow().clone()),
            Plan::Search => {
                let from = self.next.borrow().clone();
                self.search(&question, from);
            }
            Plan::EncryptedWords => {}
        }
    }

    pub(super) fn show_older(&self) {
        self.ui.show_older(
            self.older_running.get(),
            crate::shell::connection::current(),
        );
    }

    pub(super) fn older(self: &Rc<Self>, button: &gtk::Button) {
        if !button.is_sensitive() {
            return;
        }
        self.older_running.set(true);
        self.show_older();
        let held = self.device.borrow().as_ref().map_or(0, |rows| {
            rows.iter()
                .filter(|row| row.kind != crate::domain::message_kind::Kind::RoomEvent)
                .filter(|row| row.earlier_room.is_none())
                .map(|row| row.group_size.max(1))
                .sum::<usize>()
        });
        let room = self.room().clone();
        let (session, button) = (Rc::downgrade(self), button.downgrade());
        glib::spawn_future_local(async move {
            let answered = crate::support::runtime::spawn_tokio(async move {
                crate::matrix::paginate_room_back(&room, held + OLDER_STEP).await
            })
            .await
            .unwrap_or(false);
            if let Some(session) = session.upgrade() {
                session.older_running.set(false);
                session.show_older();
            }
            if let Some(button) = button.upgrade() {
                if !answered {
                    crate::support::widgets::toast_near(
                        &button,
                        &gettext("The homeserver didn't send older messages"),
                    );
                }
            }
            if let Some(session) = session.upgrade() {
                session.device.replace(None);
                session.run(true);
            }
        });
    }

    fn ask<T: Send + 'static>(
        self: &Rc<Self>,
        work: impl std::future::Future<Output = T> + Send + 'static,
        then: impl FnOnce(&Rc<Self>, T) + 'static,
    ) {
        let mine = self.round.bump();
        self.busy.set(true);
        self.ui.more.set_sensitive(false);
        self.watch_progress();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let handle = crate::support::runtime::spawn_abortable(async move {
            let _ = tx.send(work.await);
        });
        if let Some(older) = self.work.replace(Some(handle)) {
            older.abort();
        }
        // Held weakly, so a close frees the session and stops the work.
        let session = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let value = rx.await;
            let Some(session) = session.upgrade() else {
                return;
            };
            if !session.round.is_current(mine) {
                return;
            }
            session.busy.set(false);
            session.ui.more.set_sensitive(true);
            // A dropped sender in the current round means the work panicked.
            match value {
                Ok(value) => then(&session, value),
                Err(_) => session.fail(&gettext(
                    "The search stopped because of an error. Try again.",
                )),
            }
        });
    }

    pub(super) fn is_busy(&self) -> bool {
        self.busy.get()
    }

    pub(super) fn plan_now(&self) -> Plan {
        self.question().plan
    }

    pub(super) fn end_busy(&self) {
        self.round.bump();
        self.busy.set(false);
        self.ui.more.set_sensitive(true);
    }

    pub(super) fn device_reach(&self) -> Option<crate::matrix::search_progress::Reach> {
        let device = self.device.borrow();
        let rows = device.as_ref()?;
        let oldest_ms = rows
            .iter()
            .map(|row| row.timestamp_ms)
            .filter(|ms| *ms > 0)
            .min()
            .unwrap_or(0);
        (!rows.is_empty()).then_some(crate::matrix::search_progress::Reach {
            oldest_ms,
            events: rows.len(),
            at_start: false,
        })
    }

    pub(super) fn stop_work(&self) {
        if let Some(work) = self.work.take() {
            work.abort();
        }
    }

    fn fail(&self, reason: &str) {
        self.ui.failed.set_description(Some(reason));
        self.ui.more.set_visible(false);
        self.set_status(0, false);
        self.ui.stack.set_visible_child_name(view::FAILED);
    }

    fn kept(&self) -> (Vec<Found>, bool) {
        let filters: Filters = self.ui.filters.filters();
        let question = self.question();
        let device = question.plan == Plan::Device;
        let needle = crate::support::casefold::key(&question.word);
        let source = if device {
            self.device.borrow().clone().unwrap_or_default()
        } else {
            self.loaded.borrow().clone()
        };
        let mut rows: Vec<Found> = source
            .into_iter()
            .filter(|row| filters.admits(row.kind, &row.sender, &row.subject, row.timestamp_ms))
            .filter(|row| !device || row.matches(&needle))
            .collect();
        sort(&mut rows, question.order);
        if device {
            let more = rows.len() > self.device_limit.get();
            rows.truncate(self.device_limit.get());
            (rows, more)
        } else {
            (rows, self.next.borrow().is_some())
        }
    }

    pub(super) fn show(self: &Rc<Self>) {
        if self.busy.get() {
            return;
        }
        let (rows, more) = self.kept();
        let question = self.question();
        let status = self.set_status(rows.len(), more);
        self.ui.more.set_visible(more);
        let note = super::model::older_note(&status).map(|note| {
            gtk::Label::builder()
                .label(note)
                .wrap(true)
                .margin_top(12)
                .margin_bottom(12)
                .margin_start(12)
                .margin_end(12)
                .css_classes(["dimmed"])
                .build()
        });
        self.ui.list.set_placeholder(note.as_ref());
        self.stepper.set(rows.clone());
        self.ui.list.remove_all();
        self.shown.order.set(question.order);
        self.shown.rows.replace(rows.clone());
        if rows.is_empty() {
            let nothing_held = question.plan == Plan::Device
                && self.device.borrow().as_ref().is_some_and(Vec::is_empty);
            if nothing_held {
                self.ui.stack.set_visible_child_name(view::NOTHING);
                return;
            }
            self.ui
                .clear
                .set_visible(self.ui.filters.filters().is_set());
            self.ui
                .empty
                .set_description(self.no_membership().as_deref());
            self.ui
                .stack
                .set_visible_child_name(if more { view::LIST } else { view::EMPTY });
            return;
        }
        let needle = crate::support::casefold::key(&question.word);
        let on_act: OnAct = Rc::new(weak!(self as session, move |act, found| {
            session.act(act, found);
        }));
        results::append(
            &self.ui.list,
            &rows,
            &needle,
            question.order,
            &self.pinned,
            self.room(),
            &on_act,
        );
        self.ui.list.invalidate_headers();
        self.ui.stack.set_visible_child_name(view::LIST);
    }

    pub(super) fn set_continuing(&self, on: bool) {
        self.continuing.set(on);
        self.ui.more.set_label(&if on {
            gettext("Stop")
        } else {
            gettext("Show More Results")
        });
        if on {
            self.ui.more.set_visible(true);
            self.ui.more.set_sensitive(true);
        }
    }

    pub(super) fn forget_question(&self) {
        self.asked.replace(None);
    }

    pub(super) fn redraw_status(&self) {
        let (count, more) = self.last_status.get();
        self.set_status(count, more);
    }

    fn set_status(&self, count: usize, more: bool) -> super::model::Status {
        self.last_status.set((count, more));
        let filters = &self.ui.filters;
        let status = super::model::Status {
            count,
            more,
            chip: filters.chip().unwrap_or_default(),
            custom_dates: filters.custom_dates(),
            picked_user_name: filters.picked_user_name(),
            scope: self.scope(),
            from_newest: self.from_newest.get(),
            reach: self.reach_line(),
        };
        let line = super::model::status_line(&status);
        self.ui.status.set_label(&line);
        self.ui.status.set_tooltip_text(Some(&line));
        status
    }

    /// Opening closes the dialog first, so the timeline takes the focus the dialog gives back.
    pub(super) fn act(self: &Rc<Self>, act: Act, found: &Found) {
        match act {
            Act::Open | Act::Reply | Act::Quote => {
                self.stepper.opened(found);
                if let Some(dialog) = self.ui.dialog.upgrade() {
                    dialog.close();
                }
                let (target, found) = (self.target.clone(), found.clone());
                glib::idle_add_local_once(move || match act {
                    Act::Reply => target.reply(&found),
                    Act::Quote => target.quote(&found),
                    _ => target.open(&found),
                });
            }
            Act::CopyText => {
                let line = found.line(&found.name());
                self.ui.list.clipboard().set_text(&line);
                crate::support::widgets::toast_near(&self.ui.list, &gettext("Text copied"));
            }
            Act::CopyLink => {
                super::open::copy_link(self.room(), found, self.ui.list.upcast_ref());
            }
        }
    }

    pub(super) fn row_at(&self, index: i32) -> Option<Found> {
        let index = usize::try_from(index).ok()?;
        self.shown.rows.borrow().get(index).cloned()
    }

    pub(super) fn shown(&self) -> &Rc<Shown> {
        &self.shown
    }
}

fn room_event_rows(events: &[crate::matrix::RoomEventEntry], from_device: bool) -> Vec<Found> {
    let name_of = |id: &str| {
        crate::matrix::user_display_name(id)
            .unwrap_or_else(|| crate::domain::matrix_uri::localpart(id).to_owned())
    };
    events
        .iter()
        .filter_map(|event| {
            let line = super::room_event_line::line(event, &name_of)?;
            Some(Found::of_room_event(event, line, from_device))
        })
        .collect()
}

// Keeps only a room it found, so a lookup that timed out runs again with the next request.
async fn held_earlier(held: &tokio::sync::OnceCell<Room>, room: &Room) -> Option<Room> {
    let lookup = || async { crate::matrix::predecessor_above(room).await.ok_or(()) };
    held.get_or_try_init(lookup).await.ok().cloned()
}

#[cfg(test)]
mod earlier_tests {
    use matrix_sdk::ruma::room_id;
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use matrix_sdk_test::async_test;

    #[async_test]
    async fn test_failed_lookup_runs_again() {
        let server = MatrixMockServer::new().await;
        let room = crate::test_support::mock_continued_room(&server, None).await;
        let old = room_id!("!old:localhost");
        server.sync_joined_room(&room.client(), old).await;
        let held = tokio::sync::OnceCell::default();
        assert!(super::held_earlier(&held, &room).await.is_none());
        let target = serde_json::json!({"body": "moved", "replacement_room": "!next:localhost"});
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path_regex(r"/state/m\.room\.tombstone"))
            .respond_with(wiremock::ResponseTemplate::new(200).set_body_json(target))
            .expect(1)
            .mount(server.server())
            .await;
        for _ in 0..2 {
            let found = super::held_earlier(&held, &room).await.expect("the room");
            assert_eq!(found.room_id(), old);
        }
    }
}

#[cfg(test)]
mod member_tests {
    #[test]
    fn member_search_continues_to_bound() {
        assert!(super::continues(Some(true), true, 0));
        assert!(!super::continues(Some(true), false, 0));
        assert!(!super::continues(Some(true), true, super::MEMBER_LOADS));
        assert!(!super::continues(Some(false), true, 0));
        assert!(!super::continues(None, true, 0));
    }
}
