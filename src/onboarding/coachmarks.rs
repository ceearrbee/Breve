//! Every exit must call [`Sequence::teardown`], as a popover outliving its parent makes GTK log
//! critical warnings.

use gettextrs::gettext;
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;

use crate::onboarding::card::{self, Card, CardSpec};
use crate::onboarding::catalog;
use crate::onboarding::eligibility::{self, ChatPlacement, CoachStep, Depth, UiState};
use crate::onboarding::spotlight;
use crate::window::MatrixClientWindow;

const ARM_DELAY: std::time::Duration = std::time::Duration::from_millis(700);

pub(crate) const fn preferred_position(step: CoachStep) -> gtk::PositionType {
    match step {
        CoachStep::ExpressionButton | CoachStep::Composer => gtk::PositionType::Top,
        CoachStep::BuddyList | CoachStep::IconStrip | CoachStep::HomeWaiting => {
            gtk::PositionType::Right
        }
        CoachStep::HomePeople => gtk::PositionType::Left,
        CoachStep::IdentityHeader
        | CoachStep::RecoveryKey
        | CoachStep::SearchField
        | CoachStep::SortOrder
        | CoachStep::Presence
        | CoachStep::NewConversation
        | CoachStep::HomeSpaces
        | CoachStep::RoomSearch
        | CoachStep::PanelsButton
        | CoachStep::RoomMenu
        | CoachStep::MainMenu => gtk::PositionType::Bottom,
    }
}

struct State {
    steps: Vec<CoachStep>,
    index: usize,
    popover: Option<gtk::Popover>,
    /// [`Sequence::teardown`] removes this handler, so the unmap of an earlier target can't end the
    /// sequence.
    unmap: Option<(gtk::Widget, glib::SignalHandlerId)>,
    shown: bool,
    shown_steps: Vec<CoachStep>,
}

thread_local! {
    static CURRENT: RefCell<std::rc::Weak<Sequence>> = const { RefCell::new(std::rc::Weak::new()) };
}

fn take_over(sequence: &Rc<Sequence>) {
    let previous = CURRENT.with(|current| current.replace(Rc::downgrade(sequence)));
    if let Some(previous) = previous.upgrade() {
        if !Rc::ptr_eq(&previous, sequence) {
            previous.finish();
        }
    }
}

pub(crate) struct Sequence {
    state: RefCell<State>,
    window: glib::WeakRef<MatrixClientWindow>,
    depth: Depth,
}

pub(crate) fn arm(window: &MatrixClientWindow, depth: Depth) {
    arm_then(window, depth, start_now);
}

fn arm_then(
    window: &MatrixClientWindow,
    depth: Depth,
    start: impl FnOnce(&MatrixClientWindow, Depth) + 'static,
) {
    // The walk holds the surface during the wait, so no tip shows then.
    crate::onboarding::set_running(Some(crate::onboarding::state::Surface::CoachMarks));
    let weak = window.downgrade();
    glib::timeout_add_local_once(ARM_DELAY, move || {
        crate::onboarding::clear_running(crate::onboarding::state::Surface::CoachMarks);
        if let Some(window) = weak.upgrade() {
            start(&window, depth);
        }
    });
}

pub(crate) fn start_now(window: &MatrixClientWindow, depth: Depth) {
    let layout = read_layout(window);
    let steps = eligibility::eligible_steps(&layout, depth, false);
    if steps.is_empty() {
        // Set seen, so the pages don't open again at the next start.
        crate::settings::ONBOARDING_COACHMARKS_SEEN.set(true);
        crate::onboarding::present_tour_pages(window, &eligibility::pages_left(depth, &[]));
        return;
    }
    Sequence::start(window, steps, depth);
}

fn read_layout(window: &MatrixClientWindow) -> UiState {
    UiState {
        narrow: window.narrow(),
        list_collapsed: window.roster_view().is_list_collapsed(),
        chat: if window.covering_tabs() {
            ChatPlacement::Home
        } else if !window.has_docked_tabs() {
            ChatPlacement::Elsewhere
        } else {
            ChatPlacement::ThisWindow
        },
    }
}

impl Sequence {
    fn start(window: &MatrixClientWindow, steps: Vec<CoachStep>, depth: Depth) {
        let sequence = Rc::new(Self {
            state: RefCell::new(State {
                steps,
                index: 0,
                popover: None,
                unmap: None,
                shown: false,
                shown_steps: Vec::new(),
            }),
            window: window.downgrade(),
            depth,
        });
        take_over(&sequence);
        crate::onboarding::set_running(Some(crate::onboarding::state::Surface::CoachMarks));
        sequence.show_from(0);
    }

    fn target(&self, step: CoachStep) -> Option<gtk::Widget> {
        let window = self.window.upgrade()?;
        match step {
            CoachStep::BuddyList
            | CoachStep::IconStrip
            | CoachStep::IdentityHeader
            | CoachStep::RecoveryKey
            | CoachStep::Presence
            | CoachStep::SearchField
            | CoachStep::SortOrder
            | CoachStep::NewConversation => window.roster_view().onboarding_target(step),
            CoachStep::HomeSpaces | CoachStep::HomeWaiting | CoachStep::HomePeople => window
                .home_view()
                .and_then(|home| home.onboarding_target(step)),
            CoachStep::RoomSearch
            | CoachStep::PanelsButton
            | CoachStep::RoomMenu
            | CoachStep::Composer
            | CoachStep::ExpressionButton => window
                .embedded_chat()
                .and_then(|chat| chat.onboarding_target(step)),
            CoachStep::MainMenu => Some(window.main_menu_button().upcast())
                .filter(|widget: &gtk::Widget| widget.is_mapped() && widget.width() > 0),
        }
    }

    fn mapped_flags(&self) -> Vec<bool> {
        let steps = self.state.borrow().steps.clone();
        steps
            .into_iter()
            .map(|step| self.target(step).is_some())
            .collect()
    }

    fn show_from(self: &Rc<Self>, from: usize) {
        self.teardown();
        let flags = self.mapped_flags();
        let steps = self.state.borrow().steps.clone();
        let Some(index) = eligibility::advance(&flags, from) else {
            // Open the tour first, so it takes the surface and the First steps card doesn't flash.
            // A sequence that showed nothing records nothing.
            if self.state.borrow().shown || self.depth == Depth::Full {
                self.open_then_pages();
            }
            self.finish();
            return;
        };
        let step = steps[index];
        let Some(target) = self.target(step) else {
            self.finish();
            return;
        };
        let card = self.build_card(step, &flags, index);
        card::attach(&card, &target, preferred_position(step));
        if let Some(window) = self.window.upgrade() {
            dim_while_shown(&card.popover, &window, &target);
            if step == CoachStep::MainMenu {
                crate::window::main_menu_toured();
            }
        }
        card.popover.popup();
        let unmap = target.connect_unmap(weak!(self as sequence, move |_| {
            sequence.finish();
        }));
        let mut state = self.state.borrow_mut();
        state.index = index;
        state.popover = Some(card.popover);
        state.unmap = Some((target, unmap));
        state.shown = true;
        if !state.shown_steps.contains(&step) {
            state.shown_steps.push(step);
        }
    }

    fn build_card(self: &Rc<Self>, step: CoachStep, flags: &[bool], index: usize) -> Card {
        let copy = catalog::coach_copy();
        let entry = copy.iter().find(|entry| entry.step == step);
        let (position, total) = eligibility::progress(flags, index);
        let is_last = eligibility::advance(flags, index + 1).is_none();
        let card = card::build(&CardSpec {
            title: entry.map(|entry| entry.title.clone()).unwrap_or_default(),
            body: card_body(
                entry.map(|entry| entry.body.as_str()).unwrap_or_default(),
                is_last && self.depth == Depth::Quick,
            ),
            progress: (total > 1).then(|| card::progress_label(position, total)),
            dismiss: Some(gettext("Skip")),
            back: eligibility::retreat(flags, index).is_some(),
            forward: card::next_label(is_last),
            action: (is_last && self.depth == Depth::Quick).then(|| card::CardAction {
                label: gettext("Start the Guided Tour"),
                action_name: None,
            }),
        });
        if let Some(action) = card.action.as_ref() {
            let sequence = Rc::clone(self);
            action.connect_clicked(move |_| {
                sequence.finish();
                if let Some(window) = sequence.window.upgrade() {
                    start_now(&window, Depth::Full);
                }
            });
        }

        if let Some(dismiss) = card.dismiss.as_ref() {
            let sequence = Rc::clone(self);
            dismiss.connect_clicked(move |_| sequence.finish());
        }
        if let Some(back) = card.back.as_ref() {
            let sequence = Rc::clone(self);
            back.connect_clicked(move |_| sequence.step_back());
        }
        let sequence = Rc::clone(self);
        card.forward.connect_clicked(move |_| {
            let from = sequence.state.borrow().index + 1;
            sequence.show_from(from);
        });
        card
    }

    fn step_back(self: &Rc<Self>) {
        let flags = self.mapped_flags();
        let index = self.state.borrow().index;
        if let Some(previous) = eligibility::retreat(&flags, index) {
            self.show_from(previous);
        }
    }

    fn teardown(&self) {
        let (popover, unmap) = {
            let mut state = self.state.borrow_mut();
            (state.popover.take(), state.unmap.take())
        };
        if let Some(popover) = popover {
            card::release(&popover);
        }
        if let Some((target, handler)) = unmap {
            target.disconnect(handler);
        }
        if let Some(window) = self.window.upgrade() {
            spotlight::hide(&window);
        }
    }

    // Record as seen only if a card showed, so a slow first sync retries later.
    fn finish(&self) {
        CURRENT.with(|current| {
            let is_self = std::ptr::eq(current.borrow().as_ptr(), self);
            if is_self {
                current.replace(std::rc::Weak::new());
            }
        });
        let record = self.records_on_finish();
        self.teardown();
        crate::onboarding::clear_running(crate::onboarding::state::Surface::CoachMarks);
        if record {
            crate::settings::ONBOARDING_COACHMARKS_SEEN.set(true);
        }
    }

    fn open_then_pages(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        crate::settings::ONBOARDING_COACHMARKS_SEEN.set(true);
        let pages = eligibility::pages_left(self.depth, &self.state.borrow().shown_steps);
        crate::onboarding::present_tour_pages(&window, &pages);
    }

    fn records_on_finish(&self) -> bool {
        self.state.borrow().shown
    }
}

fn dim_while_shown(popover: &gtk::Popover, window: &MatrixClientWindow, target: &gtk::Widget) {
    popover.connect_map(glib::clone!(
        #[weak]
        window,
        #[weak]
        target,
        move |_| spotlight::show(&window, &target)
    ));
    popover.connect_unmap(weak!(window, move |_| spotlight::hide(&window)));
}

fn card_body(body: &str, ends_quick_start: bool) -> String {
    if ends_quick_start {
        format!(
            "{body}\n\n{}",
            gettext(
                "The Guided Tour also covers Home, tabs, reactions, threads, search, privacy, and \
                 appearance."
            )
        )
    } else {
        body.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::onboarding::eligibility::ALL_STEPS;

    #[test]
    fn composer_card_goes_above() {
        for step in ALL_STEPS {
            let position = preferred_position(step);
            let at_the_bottom = matches!(step, CoachStep::Composer | CoachStep::ExpressionButton);
            assert_eq!(
                position == gtk::PositionType::Top,
                at_the_bottom,
                "{step:?}"
            );
        }
    }

    #[test]
    fn last_quick_card_says_more() {
        assert_eq!(card_body("Text.", false), "Text.");
        let last = card_body("Text.", true);
        assert!(last.starts_with("Text.\n\n"));
        assert!(last.len() > "Text.".len() + 20);
    }

    #[test]
    fn dim_layer_needs_card() {
        crate::test_support::on_x11_for_popups();
        skip_without_gtk!();
        let app = crate::test_support::test_app();
        let window = MatrixClientWindow::new(&app);
        window.present();
        let target: gtk::Widget = window.roster_view().upcast();
        let card = card::build(&card::CardSpec {
            title: "A".to_owned(),
            body: "B".to_owned(),
            progress: None,
            dismiss: None,
            back: false,
            forward: "Next".to_owned(),
            action: None,
        });
        card::attach(&card, &target, gtk::PositionType::Bottom);
        dim_while_shown(&card.popover, &window, &target);
        assert!(!spotlight::is_shown(&window));
        card.popover.popup();
        assert!(crate::test_support::pump_until(|| card.popover.is_mapped()));
        assert!(spotlight::is_shown(&window));
        card.popover.popdown();
        assert!(crate::test_support::pump_until(|| !card
            .popover
            .is_mapped()));
        assert!(!spotlight::is_shown(&window), "dim layer removed");
        card::release(&card.popover);
        window.destroy();
    }

    #[gtk::test]
    fn armed_walk_holds_then_starts() {
        skip_without_gtk!();
        let app = crate::test_support::test_app();
        let window = MatrixClientWindow::new(&app);
        let started = Rc::new(std::cell::Cell::new(None));
        let seen = started.clone();
        arm_then(&window, Depth::Full, move |_, depth| seen.set(Some(depth)));
        assert_eq!(
            crate::onboarding::running(),
            Some(crate::onboarding::state::Surface::CoachMarks)
        );
        assert_eq!(started.get(), None, "it waits");
        crate::test_support::pump_for(ARM_DELAY * 2);
        assert_eq!(started.get(), Some(Depth::Full));
        assert_eq!(crate::onboarding::running(), None, "the hold ends");

        arm_then(&window, Depth::Quick, |_, _| {});
        crate::onboarding::set_running(Some(crate::onboarding::state::Surface::Tour));
        crate::test_support::pump_for(ARM_DELAY * 2);
        assert_eq!(
            crate::onboarding::running(),
            Some(crate::onboarding::state::Surface::Tour)
        );
        window.destroy();
    }

    #[gtk::test]
    fn card_unparents_when_sequence_ends() {
        skip_without_gtk!();
        let button = gtk::Button::new();
        let popover = gtk::Popover::new();
        popover.set_parent(&button);
        assert!(popover.parent().is_some());
        let sequence = Sequence {
            state: RefCell::new(State {
                steps: vec![CoachStep::IdentityHeader],
                index: 0,
                popover: Some(popover.clone()),
                unmap: None,
                shown: true,
                shown_steps: Vec::new(),
            }),
            window: glib::WeakRef::new(),
            depth: Depth::Full,
        };
        sequence.teardown();
        assert!(popover.parent().is_none());
        sequence.teardown();
    }

    #[gtk::test]
    fn second_sequence_ends_first() {
        skip_without_gtk!();
        let sequence = |popover: Option<gtk::Popover>| {
            Rc::new(Sequence {
                state: RefCell::new(State {
                    steps: vec![CoachStep::IdentityHeader],
                    index: 0,
                    shown: popover.is_some(),
                    popover,
                    unmap: None,
                    shown_steps: Vec::new(),
                }),
                window: glib::WeakRef::new(),
                depth: Depth::Quick,
            })
        };
        let button = gtk::Button::new();
        let popover = gtk::Popover::new();
        popover.set_parent(&button);
        let first = sequence(Some(popover.clone()));
        take_over(&first);
        take_over(&first);
        assert!(first.state.borrow().popover.is_some());
        let second = sequence(None);
        take_over(&second);
        assert!(
            first.state.borrow().popover.is_none(),
            "the first card stayed"
        );
        assert!(popover.parent().is_none());
        drop(second);
        let third = sequence(None);
        take_over(&third);
    }

    #[gtk::test]
    fn sequence_without_target_ends_safely() {
        skip_without_gtk!();
        let sequence = Rc::new(Sequence {
            state: RefCell::new(State {
                steps: ALL_STEPS.to_vec(),
                index: 0,
                popover: None,
                unmap: None,
                shown: false,
                shown_steps: Vec::new(),
            }),
            window: glib::WeakRef::new(),
            depth: Depth::Full,
        });
        assert!(sequence.mapped_flags().iter().all(|mapped| !mapped));
        sequence.show_from(0);
        assert!(sequence.state.borrow().popover.is_none());
    }

    #[gtk::test]
    fn empty_sequence_records_nothing() {
        skip_without_gtk!();
        let unshown = Sequence {
            state: RefCell::new(State {
                steps: ALL_STEPS.to_vec(),
                index: 0,
                popover: None,
                unmap: None,
                shown: false,
                shown_steps: Vec::new(),
            }),
            window: glib::WeakRef::new(),
            depth: Depth::Full,
        };
        assert!(!unshown.records_on_finish(), "unshown walk not recorded");

        let shown = Sequence {
            state: RefCell::new(State {
                steps: ALL_STEPS.to_vec(),
                index: 0,
                popover: None,
                unmap: None,
                shown: true,
                shown_steps: Vec::new(),
            }),
            window: glib::WeakRef::new(),
            depth: Depth::Full,
        };
        assert!(shown.records_on_finish(), "shown walk recorded");
    }

    // Runs the real path over a window with none of its parts on screen. A quick start records and
    // opens nothing, but a full tour the user asked for opens its pages.
    #[gtk::test]
    fn empty_window_opens_tour_pages() {
        skip_without_gtk!();
        let app = crate::test_support::test_app();
        let window = crate::window::MatrixClientWindow::new(&app);
        let run = |depth: Depth| {
            crate::settings::ONBOARDING_COACHMARKS_SEEN.set(false);
            crate::onboarding::set_running(None);
            Sequence::start(&window, ALL_STEPS.to_vec(), depth);
            (
                crate::settings::ONBOARDING_COACHMARKS_SEEN.get(),
                crate::onboarding::running(),
            )
        };
        assert_eq!(
            run(Depth::Quick),
            (false, None),
            "nothing shown, nothing kept"
        );
        let (seen, running) = run(Depth::Full);
        assert!(seen, "pages replace marks");
        assert_eq!(running, Some(crate::onboarding::state::Surface::Tour));
    }
}
