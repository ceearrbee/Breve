use std::sync::atomic::Ordering;

use matrix_sdk::ruma::events::room::history_visibility::HistoryVisibility;
use matrix_sdk::ruma::events::room::member::{MembershipState, RoomMemberEventContent};
use matrix_sdk::ruma::events::{AnySyncStateEvent, AnySyncTimelineEvent, OriginalSyncStateEvent};
use matrix_sdk::ruma::{EventId, OwnedEventId};
use matrix_sdk::{Room, RoomState};
use tokio::sync::mpsc;

use super::edit_thread::{fetched, LOOKUP_TIMEOUT};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InviteAnswer {
    // Whether messages sent before the join can be read then. `None` when that isn't known.
    Pending { reads_earlier: Option<bool> },
    Declined,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PartnerInvite {
    pub name: String,
    pub answer: InviteAnswer,
}

// The replaced event, and whether it was read and is this user's invite.
type Replaced = (OwnedEventId, bool);

// `None` when messages may be encrypted for verified devices only, which this person may not have.
fn reads_earlier(room: &Room) -> Option<bool> {
    let shown = matches!(
        room.history_visibility_or_default(),
        HistoryVisibility::Invited | HistoryVisibility::Shared | HistoryVisibility::WorldReadable
    );
    let keys_withheld = super::session::KEYS_FOR_VERIFIED_ONLY.load(Ordering::Relaxed)
        && super::known_encryption(&room.encryption_state()) != Some(false);
    (!shown || !keys_withheld).then_some(shown)
}

// `/members` leaves out `prev_content`, so the replaced event answers instead. It is read only
// once.
async fn declined_own_invite(
    room: &Room,
    leave: &OriginalSyncStateEvent<RoomMemberEventContent>,
    replaced: &mut Option<Replaced>,
) -> bool {
    let unsigned = &leave.unsigned;
    if let Some(before) = &unsigned.prev_content {
        let sender = unsigned.prev_sender.as_deref();
        return before.membership == MembershipState::Invite
            && sender.is_none_or(|sender| sender == room.own_user_id());
    }
    let Some(id) = unsigned.replaces_state.as_deref() else {
        return false;
    };
    match replaced {
        Some((known, own_invite)) if known == id => *own_invite,
        _ => {
            let own_invite = is_own_invite(room, id).await;
            *replaced = Some((id.to_owned(), own_invite));
            own_invite
        }
    }
}

async fn is_own_invite(room: &Room, id: &EventId) -> bool {
    let Some(event) = fetched(room, id, LOOKUP_TIMEOUT).await else {
        return false;
    };
    matches!(
        event.raw().deserialize(),
        Ok(AnySyncTimelineEvent::State(AnySyncStateEvent::RoomMember(event)))
            if *event.membership() == MembershipState::Invite
                && event.sender() == room.own_user_id()
    )
}

async fn partner_invite(room: &Room, replaced: &mut Option<Replaced>) -> Option<PartnerInvite> {
    if room.state() != RoomState::Joined || room.successor_room().is_some() {
        return None;
    }
    let user_id = super::profile::dm_partner(room)?;
    let Ok(Some(member)) = room.get_member_no_sync(&user_id).await else {
        return None;
    };
    let event = member.event();
    let own = room.own_user_id();
    let answer = match event.membership() {
        MembershipState::Invite if event.sender() == own => InviteAnswer::Pending {
            reads_earlier: reads_earlier(room),
        },
        MembershipState::Leave if event.sender() == user_id => {
            let leave = event.as_sync()?.as_original()?;
            if !declined_own_invite(room, leave, replaced).await {
                return None;
            }
            InviteAnswer::Declined
        }
        _ => return None,
    };
    let name = super::notifications::roster_user_name(room, &user_id, Some(&member)).await;
    Some(PartnerInvite { name, answer })
}

pub(crate) fn watch_partner_invite(room: Room) -> mpsc::UnboundedReceiver<Option<PartnerInvite>> {
    let (tx, rx) = mpsc::unbounded_channel();
    crate::support::runtime::spawn_detached(async move {
        // Subscribe before reading, or a change is lost.
        let mut stream = room.subscribe_info();
        let mut replaced = None;
        while tx.send(partner_invite(&room, &mut replaced).await).is_ok() {
            let Some(Some(_)) = crate::support::runtime::unless_closed(&tx, stream.next()).await
            else {
                break;
            };
        }
    });
    rx
}

#[cfg(test)]
mod sdk_tests {
    use std::sync::atomic::Ordering;

    use matrix_sdk::deserialized_responses::TimelineEvent;
    use matrix_sdk::ruma::events::room::history_visibility::HistoryVisibility;
    use matrix_sdk::ruma::events::room::member::MembershipState;
    use matrix_sdk::ruma::events::AnySyncStateEvent;
    use matrix_sdk::ruma::serde::Raw;
    use matrix_sdk::ruma::{event_id, room_id, user_id, RoomId, UserId};
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use matrix_sdk::{Client, Room};
    use matrix_sdk_test::event_factory::EventFactory;
    use matrix_sdk_test::{async_test, JoinedRoomBuilder};

    use super::{partner_invite, watch_partner_invite, InviteAnswer, PartnerInvite};

    fn room() -> &'static RoomId {
        room_id!("!room:localhost")
    }

    fn bob() -> &'static UserId {
        user_id!("@bob:localhost")
    }

    async fn invite_of(room: &Room) -> Option<PartnerInvite> {
        partner_invite(room, &mut None).await
    }

    // As `/members` gives it: `replaces_state` with no `prev_content`.
    async fn left_after(server: &MatrixMockServer, client: &Client, replaced: &str) {
        let unsigned = serde_json::json!({ "replaces_state": replaced });
        left_with(server, client, &unsigned).await;
    }

    async fn left_with(server: &MatrixMockServer, client: &Client, unsigned: &serde_json::Value) {
        let leave = serde_json::json!({
            "type": "m.room.member",
            "event_id": "$leave",
            "sender": bob(),
            "state_key": bob(),
            "origin_server_ts": 2,
            "content": { "membership": "leave" },
            "unsigned": unsigned,
        });
        let leave: Raw<AnySyncStateEvent> = Raw::from_json_string(leave.to_string()).expect("JSON");
        server
            .sync_room(
                client,
                JoinedRoomBuilder::new(room()).add_state_event(leave),
            )
            .await;
    }

    fn earlier(sender: &UserId, membership: MembershipState) -> TimelineEvent {
        EventFactory::new()
            .room(room())
            .member(sender)
            .membership(membership)
            .state_key(bob())
            .event_id(event_id!("$earlier"))
            .into_event()
    }

    async fn direct_room(server: &MatrixMockServer, client: &Client) -> Room {
        let f = EventFactory::new();
        server
            .mock_sync()
            .ok_and_run(client, |builder| {
                builder.add_joined_room(JoinedRoomBuilder::new(room()));
                builder.add_global_account_data(f.direct().add_user(bob().to_owned(), room()));
            })
            .await;
        client.get_room(room()).expect("the room")
    }

    async fn member(
        server: &MatrixMockServer,
        client: &Client,
        sender: &UserId,
        now: MembershipState,
        before: Option<MembershipState>,
    ) {
        let f = EventFactory::new().room(room());
        let mut event = f.member(sender).membership(now).display_name("Bob");
        event = event.state_key(bob());
        if let Some(before) = before {
            event = event.previous(before);
        }
        server
            .sync_room(
                client,
                JoinedRoomBuilder::new(room()).add_state_event(event),
            )
            .await;
    }

    #[async_test]
    async fn test_pending_until_partner_joins() {
        let (server, client) = crate::test_support::mock_client().await;
        let own = client.user_id().expect("signed in").to_owned();
        let room = direct_room(&server, &client).await;
        assert_eq!(invite_of(&room).await, None, "no member event yet");

        member(&server, &client, &own, MembershipState::Invite, None).await;
        let invite = invite_of(&room).await.expect("a pending invite");
        assert_eq!(invite.name, "Bob");
        assert_eq!(
            invite.answer,
            InviteAnswer::Pending {
                reads_earlier: Some(true)
            }
        );

        let before = Some(MembershipState::Invite);
        member(&server, &client, bob(), MembershipState::Join, before).await;
        assert_eq!(invite_of(&room).await, None);
    }

    #[async_test]
    async fn test_joined_history_hides_earlier() {
        let (server, client) = crate::test_support::mock_client().await;
        let own = client.user_id().expect("signed in").to_owned();
        let room = direct_room(&server, &client).await;
        member(&server, &client, &own, MembershipState::Invite, None).await;
        let f = EventFactory::new().room(room.room_id());
        server
            .sync_room(
                &client,
                JoinedRoomBuilder::new(room.room_id()).add_state_event(
                    f.room_history_visibility(HistoryVisibility::Joined)
                        .sender(&own),
                ),
            )
            .await;
        assert_eq!(
            invite_of(&room).await.map(|invite| invite.answer),
            Some(InviteAnswer::Pending {
                reads_earlier: Some(false)
            })
        );
    }

    #[async_test]
    async fn test_decline_told_from_leave() {
        let (server, client) = crate::test_support::mock_client().await;
        let own = client.user_id().expect("signed in").to_owned();
        let room = direct_room(&server, &client).await;

        let invite = Some(MembershipState::Invite);
        member(
            &server,
            &client,
            bob(),
            MembershipState::Leave,
            invite.clone(),
        )
        .await;
        assert_eq!(
            invite_of(&room).await.map(|invite| invite.answer),
            Some(InviteAnswer::Declined)
        );

        member(&server, &client, &own, MembershipState::Leave, invite).await;
        assert_eq!(invite_of(&room).await, None, "a canceled invite");

        let join = Some(MembershipState::Join);
        member(&server, &client, bob(), MembershipState::Leave, join).await;
        assert_eq!(invite_of(&room).await, None, "they left");
    }

    #[async_test]
    async fn test_foreign_invite_ignored() {
        let (server, client) = crate::test_support::mock_client().await;
        let room = direct_room(&server, &client).await;
        let carol = user_id!("@carol:localhost");
        member(&server, &client, carol, MembershipState::Invite, None).await;
        assert_eq!(invite_of(&room).await, None);
    }

    #[async_test]
    async fn test_watch_follows_answer() {
        let (server, client) = crate::test_support::mock_client().await;
        let own = client.user_id().expect("signed in").to_owned();
        let room = direct_room(&server, &client).await;
        member(&server, &client, &own, MembershipState::Invite, None).await;
        let mut states = watch_partner_invite(room);
        assert!(states.recv().await.expect("a first state").is_some());

        let before = Some(MembershipState::Invite);
        member(&server, &client, bob(), MembershipState::Join, before).await;
        while states.recv().await.expect("a later state").is_some() {}
    }

    #[async_test]
    async fn test_verified_only_makes_no_promise() {
        let (server, client) = crate::test_support::mock_client().await;
        let own = client.user_id().expect("signed in").to_owned();
        let room = direct_room(&server, &client).await;
        member(&server, &client, &own, MembershipState::Invite, None).await;
        let f = EventFactory::new().room(room.room_id()).sender(&own);
        server
            .sync_room(
                &client,
                JoinedRoomBuilder::new(room.room_id()).add_state_event(f.room_encryption()),
            )
            .await;
        // What the client was built with counts, and a later change of the setting doesn't.
        let built_with = &crate::matrix::session::KEYS_FOR_VERIFIED_ONLY;
        built_with.store(true, Ordering::Relaxed);
        assert_eq!(
            invite_of(&room).await.map(|invite| invite.answer),
            Some(InviteAnswer::Pending {
                reads_earlier: None
            })
        );
        built_with.store(false, Ordering::Relaxed);
        assert_eq!(
            invite_of(&room).await.map(|invite| invite.answer),
            Some(InviteAnswer::Pending {
                reads_earlier: Some(true)
            })
        );
    }

    #[async_test]
    async fn test_decline_read_from_replaced_event() {
        let (server, client) = crate::test_support::mock_client().await;
        let own = client.user_id().expect("signed in").to_owned();
        let room = direct_room(&server, &client).await;
        left_after(&server, &client, "$earlier").await;
        server
            .mock_room_event()
            .ok(earlier(&own, MembershipState::Invite))
            .expect(1)
            .mount()
            .await;

        let mut replaced = None;
        for _ in 0..2 {
            assert_eq!(
                partner_invite(&room, &mut replaced)
                    .await
                    .map(|invite| invite.answer),
                Some(InviteAnswer::Declined),
                "the second read asks nothing"
            );
        }
    }

    #[async_test]
    async fn test_other_leaves_show_nothing() {
        let carol = user_id!("@carol:localhost");
        for (sender, before) in [
            (carol, MembershipState::Invite),
            (bob(), MembershipState::Join),
        ] {
            let (server, client) = crate::test_support::mock_client().await;
            let room = direct_room(&server, &client).await;
            left_after(&server, &client, "$earlier").await;
            server
                .mock_room_event()
                .ok(earlier(sender, before))
                .mount()
                .await;
            assert_eq!(invite_of(&room).await, None);
        }
    }

    #[async_test]
    async fn test_synced_decline_names_inviter() {
        let (server, client) = crate::test_support::mock_client().await;
        let own = client.user_id().expect("signed in").to_owned();
        let room = direct_room(&server, &client).await;
        let carol = user_id!("@carol:localhost");
        for (inviter, declined) in [(carol, false), (&*own, true)] {
            let unsigned = serde_json::json!({
                "prev_content": { "membership": "invite" },
                "prev_sender": inviter,
            });
            left_with(&server, &client, &unsigned).await;
            assert_eq!(invite_of(&room).await.is_some(), declined, "{inviter}");
        }
    }

    #[async_test]
    async fn test_unreadable_replaced_event_shows_nothing() {
        let (server, client) = crate::test_support::mock_client().await;
        let room = direct_room(&server, &client).await;
        left_after(&server, &client, "$earlier").await;
        server
            .mock_room_event()
            .error_unrecognized()
            .expect(1)
            .mount()
            .await;
        let mut replaced = None;
        for _ in 0..2 {
            assert_eq!(partner_invite(&room, &mut replaced).await, None);
        }
    }

    #[async_test]
    async fn test_upgraded_room_shows_nothing() {
        let (server, client) = crate::test_support::mock_client().await;
        let own = client.user_id().expect("signed in").to_owned();
        let room = direct_room(&server, &client).await;
        member(&server, &client, &own, MembershipState::Invite, None).await;
        let f = EventFactory::new().room(room.room_id()).sender(&own);
        let upgraded = f.room_tombstone("moved", room_id!("!next:localhost"));
        server
            .sync_room(
                &client,
                JoinedRoomBuilder::new(room.room_id()).add_state_event(upgraded),
            )
            .await;
        assert_eq!(invite_of(&room).await, None);
    }
}
