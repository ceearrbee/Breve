use adw::prelude::*;
use gettextrs::gettext;
use matrix_sdk::Room;

thread_local! {
    static RUNNING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

struct Running;

impl Running {
    fn start() -> Self {
        RUNNING.with(|running| running.set(true));
        Self
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.with(|running| running.set(false));
    }
}

pub(crate) fn follow(anchor: &gtk::Widget, room: Room, busy: impl Fn(bool) + Clone + 'static) {
    if RUNNING.with(std::cell::Cell::get) {
        return;
    }
    let running = Running::start();
    busy(true);
    let lookup = room.clone();
    crate::support::widgets::on_tokio(
        anchor,
        async move { crate::matrix::predecessor_facts(&lookup).await },
        move |anchor, facts| {
            drop(running);
            busy(false);
            let Ok(facts) = facts else {
                return;
            };
            let Some(facts) = facts else {
                crate::support::widgets::toast_near(
                    anchor,
                    &gettext("Couldn't get the details of the earlier room. Try again."),
                );
                return;
            };
            if facts.joined {
                open(anchor, room, busy);
                return;
            }
            let words = crate::domain::room_link::follow_words(
                crate::domain::room_link::Direction::Earlier,
                facts.name.as_deref(),
                facts.server.as_deref(),
                facts.members,
            );
            let weak = anchor.downgrade();
            let dialog = crate::support::widgets::confirm_dialog(
                &words.heading,
                &words.body,
                &words.verb,
                adw::ResponseAppearance::Suggested,
                move || {
                    if let Some(anchor) = weak.upgrade() {
                        open(&anchor, room.clone(), busy.clone());
                    }
                },
            );
            let parent = anchor.clone();
            crate::support::parent_prompt::when_allowed(
                anchor.upcast_ref(),
                crate::domain::parental::Limit::Joining,
                move || dialog.present(Some(&parent)),
            );
        },
    );
}

fn open(anchor: &gtk::Widget, room: Room, busy: impl Fn(bool) + 'static) {
    if RUNNING.with(std::cell::Cell::get) {
        return;
    }
    let running = Running::start();
    busy(true);
    // The click starts a new open, which makes any pending open from a search result stale.
    let stamp = crate::support::generation::start_open();
    crate::support::widgets::on_tokio_try(
        anchor,
        async move { crate::matrix::follow_predecessor(&room).await },
        move |anchor, result| {
            drop(running);
            busy(false);
            match result {
                Ok(Some(room_id)) => {
                    crate::application::open_room_from(anchor, room_id.as_str(), stamp);
                }
                Ok(None) => {}
                Err(error) => crate::moderation::report_failure(
                    anchor,
                    &gettext("Couldn't open the earlier room."),
                    &error.to_string(),
                ),
            }
        },
    );
}
