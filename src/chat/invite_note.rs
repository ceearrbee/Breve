use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;

use super::ChatView;
use crate::matrix::partner_invite::{InviteAnswer, PartnerInvite};
use crate::models::RoomObject;

fn note_text(invite: &PartnerInvite) -> String {
    match invite.answer {
        InviteAnswer::Pending {
            reads_earlier: Some(true),
        } => gettext(
            "{name} hasn't accepted your invite yet. They can read what you send now after they accept.",
        ),
        InviteAnswer::Pending {
            reads_earlier: Some(false),
        } => gettext(
            "{name} hasn't accepted your invite yet. They won't see messages from before they join.",
        ),
        InviteAnswer::Pending {
            reads_earlier: None,
        } => gettext("{name} hasn't accepted your invite yet."),
        InviteAnswer::Declined => gettext("{name} declined your invite."),
    }
    .replace("{name}", &invite.name)
}

impl ChatView {
    pub(super) fn watch_partner_invite(&self, room: &RoomObject) {
        self.show_partner_invite(None);
        let Some(room) = room.room() else {
            return;
        };
        let handle = crate::support::runtime::drive(
            self,
            async move { crate::matrix::partner_invite::watch_partner_invite(room) },
            |view, invite| view.show_partner_invite(invite.as_ref()),
        );
        super::imp::rewatch(&self.imp().notices.partner_invite_watch, handle);
    }

    pub(crate) fn show_partner_invite(&self, invite: Option<&PartnerInvite>) {
        let note = self.imp().invite_note.get();
        if let Some(invite) = invite {
            note.set_title(&note_text(invite));
            let again = gettext("Invite Again");
            note.set_button_label(
                (invite.answer == InviteAnswer::Declined).then_some(again.as_str()),
            );
        }
        note.set_revealed(invite.is_some());
    }

    pub(super) fn invite_partner_again(&self) {
        let room = self.imp().room.borrow().as_ref().and_then(RoomObject::room);
        let partner = room.as_ref().and_then(crate::matrix::dm_partner);
        let (Some(room), Some(partner)) = (room, partner) else {
            return;
        };
        let weak = self.downgrade();
        if crate::support::parent_prompt::refuses(
            Some(self.upcast_ref()),
            crate::domain::parental::Limit::NewConversations,
            move || {
                if let Some(view) = weak.upgrade() {
                    view.invite_partner_again();
                }
            },
        ) {
            return;
        }
        self.imp().invite_note.set_sensitive(false);
        crate::support::widgets::on_tokio_try(
            self,
            async move { crate::matrix::invite_user(&room, partner.as_str()).await },
            move |view, result| {
                view.imp().invite_note.set_sensitive(true);
                if let Err(error) = result {
                    tracing::warn!(%error, "failed to invite again");
                    let head = gettext("Couldn't send the invite.");
                    let why = crate::domain::error_text::reason_of(&error);
                    crate::support::widgets::toast_near(view, format!("{head} {why}").trim_end());
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::serde::Raw;
    use matrix_sdk::ruma::{room_id, user_id};
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use matrix_sdk_test::event_factory::EventFactory;
    use matrix_sdk_test::JoinedRoomBuilder;
    use wiremock::matchers::{method, path_regex};
    use wiremock::{Mock, ResponseTemplate};

    use super::*;
    use crate::support::runtime::block_on_worker;

    fn invite(answer: InviteAnswer) -> PartnerInvite {
        PartnerInvite {
            name: "Bob".to_owned(),
            answer,
        }
    }

    #[test]
    fn invite_note_follows_answer() {
        skip_without_gtk!();
        let (view, _asked) = crate::chat::tests::view_with_command();
        let note = view.imp().invite_note.get();
        assert!(!note.is_revealed());

        view.show_partner_invite(Some(&invite(InviteAnswer::Pending {
            reads_earlier: Some(true),
        })));
        assert!(note.is_revealed());
        assert!(note.title().starts_with("Bob hasn't accepted"));
        assert!(note.title().contains("can read"));
        assert_eq!(note.button_label(), None);

        view.show_partner_invite(Some(&invite(InviteAnswer::Pending {
            reads_earlier: Some(false),
        })));
        assert!(note.title().contains("won't see"));

        view.show_partner_invite(Some(&invite(InviteAnswer::Pending {
            reads_earlier: None,
        })));
        assert_eq!(note.title(), "Bob hasn't accepted your invite yet.");

        view.show_partner_invite(Some(&invite(InviteAnswer::Declined)));
        assert_eq!(note.title(), "Bob declined your invite.");
        assert_eq!(note.button_label().as_deref(), Some("Invite Again"));

        view.show_partner_invite(None);
        assert!(!note.is_revealed());
    }

    #[test]
    fn invite_note_keeps_message_box() {
        skip_without_gtk!();
        let (view, _asked) = crate::chat::tests::view_with_command();
        view.show_partner_invite(Some(&invite(InviteAnswer::Declined)));
        assert!(view.imp().composer_bar.property::<bool>("visible"));
        assert!(!view.imp().invite_note.is_ancestor(&*view.imp().stack));
    }

    // A direct message whose other person declined, on a homeserver that answers an invite with
    // `status`.
    fn declined_room(status: u16) -> (MatrixMockServer, RoomObject) {
        let (server, room) = block_on_worker(async move {
            let (server, client) = crate::test_support::mock_client().await;
            let own = client.user_id().expect("signed in").to_owned();
            let (id, bob) = (room_id!("!room:localhost"), user_id!("@bob:localhost"));
            let f = EventFactory::new();
            server
                .mock_sync()
                .ok_and_run(&client, |builder| {
                    builder.add_global_account_data(f.direct().add_user(bob.to_owned(), id));
                })
                .await;
            let decline = serde_json::json!({
                "type": "m.room.member",
                "event_id": "$decline",
                "sender": bob,
                "state_key": bob,
                "origin_server_ts": 2,
                "content": { "membership": "leave" },
                "unsigned": {
                    "prev_content": { "membership": "invite", "displayname": "Bob" },
                    "prev_sender": own,
                },
            });
            let decline = Raw::from_json_string(decline.to_string()).expect("JSON");
            let room = JoinedRoomBuilder::new(id).add_state_event(decline);
            let room = server.sync_room(&client, room).await;
            Mock::given(method("POST"))
                .and(path_regex(r"/rooms/.*/invite$"))
                .respond_with(ResponseTemplate::new(status).set_body_json(serde_json::json!({})))
                .mount(server.server())
                .await;
            (server, room)
        });
        (server, RoomObject::new(&room))
    }

    // The user each invite request names.
    fn invited(server: &MatrixMockServer) -> Vec<serde_json::Value> {
        let sent = glib::MainContext::new().block_on(server.server().received_requests());
        sent.unwrap_or_default()
            .iter()
            .filter(|request| request.url.path().ends_with("/invite"))
            .map(|request| {
                request.body_json::<serde_json::Value>().expect("JSON")["user_id"].take()
            })
            .collect()
    }

    #[test]
    fn opened_room_shows_decline() {
        skip_without_gtk!();
        let (_server, room) = declined_room(200);
        let view = ChatView::default();
        view.open(&room);
        let note = view.imp().invite_note.get();
        assert!(crate::test_support::pump_until(|| note.is_revealed()));
        assert_eq!(note.button_label().as_deref(), Some("Invite Again"));
    }

    #[test]
    fn invite_again_sends_one_invite() {
        skip_without_gtk!();
        for status in [200, 403] {
            let (server, room) = declined_room(status);
            let view = ChatView::default();
            view.imp().room.replace(Some(room));
            let note = view.imp().invite_note.get();
            note.imp().button.emit_clicked();
            assert!(!note.is_sensitive(), "busy while it sends");
            assert!(
                crate::test_support::pump_until(|| note.is_sensitive()),
                "usable again after {status}"
            );
            assert_eq!(invited(&server), ["@bob:localhost"], "{status}");
        }
    }
}
