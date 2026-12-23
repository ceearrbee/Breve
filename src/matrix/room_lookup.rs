use matrix_sdk::{ruma::RoomId, Client, Room};

pub(crate) fn room_by_id(client: &Client, id: &str) -> Option<Room> {
    RoomId::parse(id).ok().and_then(|id| client.get_room(&id))
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::room_id;

    #[matrix_sdk_test::async_test]
    async fn test_known_id_finds_room() {
        let (server, client) = crate::test_support::mock_client().await;
        server
            .sync_joined_room(&client, room_id!("!r:localhost"))
            .await;
        let room = super::room_by_id(&client, "!r:localhost").expect("known room");
        assert_eq!(room.room_id(), room_id!("!r:localhost"));
    }

    #[matrix_sdk_test::async_test]
    async fn test_lookup_rejects_junk_unknown() {
        let (_server, client) = crate::test_support::mock_client().await;
        assert!(super::room_by_id(&client, "not a room id").is_none());
        assert!(super::room_by_id(&client, "").is_none());
        assert!(super::room_by_id(&client, "!unknown:localhost").is_none());
    }
}
