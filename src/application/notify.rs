use gettextrs::gettext;

use super::*;
use crate::matrix::notify_actions::{NotifAction, NotifEvent, NotifThread};

// A reply still in the queue goes out later, so the user mustn't send it again.
fn reply_notice(delivery: crate::matrix::Delivery) -> Option<(String, String)> {
    match delivery {
        crate::matrix::Delivery::Sent => None,
        crate::matrix::Delivery::Waiting => Some((
            gettext("Your reply has not been sent yet"),
            gettext("It will be sent when the homeserver accepts it. Don't send it again."),
        )),
        crate::matrix::Delivery::Failed => Some((
            gettext("Your reply was not sent"),
            gettext("Open the conversation to send it again."),
        )),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum LeftRoomResponse {
    Raise,
    Explain,
    RefuseReply,
    Nothing,
}

fn left_room_response(action: &NotifAction, has_tab: bool) -> LeftRoomResponse {
    match action {
        NotifAction::MarkRead | NotifAction::Decline => LeftRoomResponse::Nothing,
        NotifAction::ReplyText(_) => LeftRoomResponse::RefuseReply,
        NotifAction::Open | NotifAction::Reply if has_tab => LeftRoomResponse::Raise,
        NotifAction::Open | NotifAction::Reply => LeftRoomResponse::Explain,
    }
}

// The send queue still holds the reply after this wait.
const REPLY_PATIENCE: std::time::Duration = std::time::Duration::from_mins(2);

/// A later session can contain the same room ID and must not handle a press from session
/// `generation`.
pub(super) fn can_respond(generation: u64) -> bool {
    crate::matrix::session_is(generation)
}

fn late_reply() -> Option<(String, String)> {
    let opens_at = crate::support::parent_lock::resting_until()?;
    Some((
        gettext("Your reply was not sent"),
        gettext("Breve opens again at {time}.")
            .replace("{time}", &crate::support::time::hour_label(opens_at)),
    ))
}

impl MatrixClientApplication {
    /// The text of a typed reply never reaches a log.
    pub(super) fn handle_notification(&self, event: NotifEvent) {
        let NotifEvent {
            room_id,
            thread,
            action,
            token,
        } = event;
        if let Some(left) = self.left_room(&room_id) {
            let has_tab = self.shown_room_tab(&room_id).is_some();
            match left_room_response(&action, has_tab) {
                LeftRoomResponse::Raise => {
                    raise_left_room_in(&self.windows(), &room_id, token.as_deref());
                }
                LeftRoomResponse::Explain => self.explain_removal(left, None),
                LeftRoomResponse::RefuseReply => self.explain_removal(left, Some(room_id)),
                LeftRoomResponse::Nothing => {}
            }
            return;
        }
        match action {
            NotifAction::Open | NotifAction::Reply => {
                let opening = self.open_room_now(&room_id);
                let compose = action == NotifAction::Reply && thread.is_none();
                self.raise_room(&room_id, token.as_deref(), compose);
                if let Some(thread) = thread.filter(|_| opening == super::open::Opening::Chat) {
                    self.open_room_and_thread(room_id.as_str(), thread.root.as_str(), None);
                }
            }
            NotifAction::MarkRead => self.mark_notified_read(&room_id, thread),
            NotifAction::ReplyText(text) => {
                // A notification from before the allowed hours ended stays on screen.
                if let Some((title, body)) = late_reply() {
                    let generation = crate::matrix::current_session_generation();
                    self.notify_reply_failed(room_id, title, body, generation);
                } else {
                    self.send_reply(&room_id, text, thread);
                }
            }
            NotifAction::Decline => self.decline_ring(&room_id),
        }
    }

    fn raise_room(&self, room_id: &RoomId, token: Option<&str>, compose: bool) {
        let shown = self.shown_room_tab(room_id);
        let window = match &shown {
            Some((window, _)) => Some(window.clone()),
            None => self.roster_window().map(Cast::upcast),
        };
        // On Wayland a mapped window only comes to the front with the press's token, which GTK
        // passes to `xdg_activation_v1`.
        if let (Some(window), Some(token)) = (window, token) {
            window.set_startup_id(token);
        }
        if let (Some((_, tab)), true) = (shown, compose) {
            tab.chat_view().focus_composer();
        }
    }

    fn shown_room_tab(&self, room_id: &RoomId) -> Option<(gtk::Window, crate::room_tab::RoomTab)> {
        shown_room_tab_in(&self.windows(), room_id)
    }

    fn left_room(&self, room_id: &RoomId) -> Option<matrix_sdk::Room> {
        let client = self.imp().session.borrow().clone()?;
        client
            .get_room(room_id)
            .filter(|room| !super::invite::openable(room.state()))
    }

    fn explain_removal(&self, room: matrix_sdk::Room, reply_to: Option<OwnedRoomId>) {
        let generation = crate::matrix::current_session_generation();
        glib::spawn_future_local(weak!(self as app, async move {
            let removal = crate::support::runtime::spawn_tokio(async move {
                crate::matrix::own_removal::removal_of(&room).await
            })
            .await;
            if !can_respond(generation) {
                return;
            }
            let sentence = match removal {
                Ok(removal) => removal.map_or_else(
                    || gettext("You're not in this room."),
                    |removal| removal.sentence(),
                ),
                Err(_) if reply_to.is_none() => return,
                Err(_) => gettext("Action stopped due to an error. See the log for details."),
            };
            if let Some(room_id) = reply_to {
                app.notify_reply_failed(
                    room_id,
                    gettext("Your reply was not sent"),
                    sentence,
                    generation,
                );
                return;
            }
            let window = app
                .roster_window()
                .map(Cast::upcast::<gtk::Window>)
                .or_else(|| app.active_window());
            if let Some(window) = window {
                window.present();
                crate::support::widgets::toast_near(&window, &sentence);
            }
        }));
    }

    fn mark_notified_read(&self, room_id: &RoomId, thread: Option<NotifThread>) {
        let Some(room) = self.joined_room(room_id) else {
            return;
        };
        let public = crate::settings::public_receipts_in(room_id.as_str());
        crate::support::runtime::spawn_detached(async move {
            if let Some(thread) = thread {
                crate::logging::warn_err(
                    "failed to mark notification thread read",
                    crate::matrix::timeline::mark_thread_read(&room, thread, public).await,
                );
            } else {
                crate::logging::warn_err(
                    "failed to mark notification room read",
                    crate::matrix::mark_read(&room, public).await,
                );
            }
        });
    }

    fn decline_ring(&self, room_id: &RoomId) {
        let Some(room) = self.joined_room(room_id) else {
            return;
        };
        crate::support::runtime::spawn_detached(async move {
            crate::logging::warn_err(
                "failed to decline call",
                crate::matrix::ring::decline(&room).await,
            );
        });
    }

    fn send_reply(&self, room_id: &RoomId, text: String, thread: Option<NotifThread>) {
        let Some(room) = self.joined_room(room_id) else {
            return;
        };
        let room_id = room_id.to_owned();
        let generation = crate::matrix::current_session_generation();
        glib::spawn_future_local(weak!(self as app, async move {
            let delivery = crate::support::runtime::spawn_tokio(async move {
                crate::matrix::send_text_tracked(&room, text, thread.as_ref(), REPLY_PATIENCE).await
            })
            .await
            .unwrap_or(crate::matrix::Delivery::Failed);
            if let Some((title, body)) = reply_notice(delivery) {
                tracing::warn!(?delivery, "reply from notification not sent yet");
                app.notify_reply_failed(room_id, title, body, generation);
            }
        }));
    }

    /// Returns `false` once the session of `generation` has ended, as the Show button would open a
    /// room of another account.
    pub(super) fn notify_reply_failed(
        &self,
        room_id: OwnedRoomId,
        title: String,
        body: String,
        generation: u64,
    ) -> bool {
        if !can_respond(generation) {
            return false;
        }
        let button = gettext("Show");
        let (pressed, mut press) = tokio::sync::mpsc::unbounded_channel();
        crate::support::runtime::spawn_detached(async move {
            if let Err(error) =
                crate::matrix::show_action_notice(title, body, button, pressed).await
            {
                tracing::debug!(%error, "failed to show failed-reply notification");
            }
        });
        glib::spawn_future_local(weak!(self as app, async move {
            if press.recv().await.is_some() && can_respond(generation) {
                app.open_room_now(&room_id);
                app.raise_room(&room_id, None, true);
            }
        }));
        true
    }

    fn joined_room(&self, room_id: &RoomId) -> Option<matrix_sdk::Room> {
        let client = self.imp().session.borrow().clone()?;
        client
            .get_room(room_id)
            .filter(|room| room.state() == matrix_sdk::RoomState::Joined)
    }
}

fn shown_room_tab_in(
    windows: &[gtk::Window],
    room_id: &RoomId,
) -> Option<(gtk::Window, crate::room_tab::RoomTab)> {
    crate::chat_window::room_tab_anywhere(windows, room_id.as_str(), None).or_else(|| {
        windows.iter().find_map(|window| {
            crate::chat_window::room_tabs_of(window)
                .into_iter()
                .find(|tab| tab.room_id() == room_id.as_str())
                .map(|tab| (window.clone(), tab))
        })
    })
}

fn raise_left_room_in(windows: &[gtk::Window], room_id: &RoomId, token: Option<&str>) {
    let Some((window, tab)) = shown_room_tab_in(windows, room_id) else {
        return;
    };
    if let Some(token) = token {
        window.set_startup_id(token);
    }
    crate::chat_window::raise_tab(&window, &tab);
}

#[cfg(test)]
mod tests {
    use super::{can_respond, left_room_response, LeftRoomResponse, NotifAction};

    #[test]
    fn late_reply_refused_outside_hours() {
        use crate::domain::parental::{Hours, Settings};
        use crate::support::parent_lock::hold;
        // Six hours away, so the clock can't reach them during the test.
        let from = u8::try_from((glib::DateTime::now_local().expect("now").hour() + 6) % 24)
            .expect("an hour");
        let until = (from + 1) % 24;
        let closed = Settings {
            hours: Some(Hours { from, until }),
            ..Default::default()
        };
        hold(Some(closed.clone()));
        let (_, body) = super::late_reply().expect("a refusal");
        assert!(
            body.contains(&crate::support::time::hour_label(from)),
            "{body}"
        );
        hold(Some(Settings {
            enabled: false,
            ..closed
        }));
        assert_eq!(super::late_reply(), None, "main switch off");
        hold(None);
        assert_eq!(super::late_reply(), None);
    }

    #[test]
    fn waiting_reply_warns_against_resend() {
        use crate::matrix::Delivery;
        assert_eq!(super::reply_notice(Delivery::Sent), None);
        let (_, waiting) = super::reply_notice(Delivery::Waiting).expect("a notice");
        assert!(waiting.contains("Don't send it again"));
        let (_, failed) = super::reply_notice(Delivery::Failed).expect("a notice");
        assert!(failed.contains("send it again"));
    }

    #[test]
    fn left_room_press_response() {
        assert_eq!(
            left_room_response(&NotifAction::Open, true),
            LeftRoomResponse::Raise
        );
        assert_eq!(
            left_room_response(&NotifAction::Open, false),
            LeftRoomResponse::Explain
        );
        assert_eq!(
            left_room_response(&NotifAction::Reply, true),
            LeftRoomResponse::Raise
        );
        assert_eq!(
            left_room_response(&NotifAction::ReplyText("hi".into()), true),
            LeftRoomResponse::RefuseReply
        );
        assert_eq!(
            left_room_response(&NotifAction::MarkRead, false),
            LeftRoomResponse::Nothing
        );
    }

    #[test]
    fn left_room_press_selects_tab() {
        use crate::chat_window::{ChatWindow, Raise};
        use crate::models::RoomObject;
        use adw::subclass::prelude::*;
        use glib::prelude::*;
        skip_without_gtk!();
        let app = crate::test_support::breve_app();
        let room = |id: &str| -> RoomObject { crate::test_support::room_object(id, id) };
        let window = ChatWindow::new(&app);
        let view = window.imp().tab_view.get();
        crate::chat_window::add_or_focus_in(&view, &room("!left:example.org"), Raise::Now);
        crate::chat_window::add_or_focus_in(&view, &room("!other:example.org"), Raise::Now);
        let selected = |view: &adw::TabView| {
            view.selected_page()
                .and_then(|page| page.child().downcast::<crate::room_tab::RoomTab>().ok())
                .map(|tab| tab.room_id())
        };
        assert_eq!(selected(&view).as_deref(), Some("!other:example.org"));
        let windows = [window.clone().upcast::<gtk::Window>()];
        super::raise_left_room_in(
            &windows,
            matrix_sdk::ruma::room_id!("!left:example.org"),
            None,
        );
        assert_eq!(selected(&view).as_deref(), Some("!left:example.org"));
    }

    #[test]
    fn ended_session_reply_failure_silent() {
        skip_without_gtk!();
        crate::matrix::set_session_active(true);
        let generation = crate::matrix::current_session_generation();
        crate::matrix::retire_session_generation();
        let app = crate::application::MatrixClientApplication::new(
            "io.github.ceearrbee.Breve.NotifyTest",
            gtk::gio::ApplicationFlags::NON_UNIQUE,
        );
        let room_id = matrix_sdk::ruma::owned_room_id!("!r:example.org");
        assert!(!app.notify_reply_failed(room_id, String::new(), String::new(), generation));
        crate::matrix::set_session_active(false);
    }

    #[test]
    fn ended_session_press_ignored() {
        crate::matrix::set_session_active(true);
        let first = crate::matrix::current_session_generation();
        assert!(can_respond(first));

        crate::matrix::retire_session_generation();
        assert!(!can_respond(first), "the press's session ended");
        assert!(can_respond(crate::matrix::current_session_generation()));

        crate::matrix::set_session_active(false);
        assert!(!can_respond(crate::matrix::current_session_generation()));
    }
}
