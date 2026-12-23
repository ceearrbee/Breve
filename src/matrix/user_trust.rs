//! A user no shared encrypted room tracks has no identity in the crypto store.

use futures_util::StreamExt;
use matrix_sdk::ruma::UserId;
use matrix_sdk::{Client, Room, RoomMemberships};
use tokio::sync::mpsc;

use super::EncryptionError;
use crate::domain::user_trust::{order_devices, TrustState, UserDevice};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UserTrust {
    pub state: TrustState,
    pub devices: Vec<UserDevice>,
}

pub(crate) async fn trust_state(
    client: &Client,
    user_id: &UserId,
) -> Result<TrustState, EncryptionError> {
    let identity = client
        .encryption()
        .get_user_identity(user_id)
        .await
        .map_err(EncryptionError::new)?;
    Ok(TrustState::of(identity.as_ref().map(|identity| {
        (identity.is_verified(), identity.was_previously_verified())
    })))
}

/// Returns (verified, total) of the other people in the room. `None` if the store can't tell: not
/// every member is loaded, or this device isn't verified itself.
pub(crate) async fn verified_people(
    room: &Room,
) -> Result<Option<(usize, usize)>, EncryptionError> {
    let (client, own) = (room.client(), room.own_user_id());
    if !room.are_members_synced() || trust_state(&client, own).await? != TrustState::Verified {
        return Ok(None);
    }
    let members = room
        .members_no_sync(RoomMemberships::ACTIVE)
        .await
        .map_err(EncryptionError::new)?;
    let (mut verified, mut others) = (0, 0);
    for member in members.iter().filter(|member| member.user_id() != own) {
        others += 1;
        if trust_state(&client, member.user_id()).await? == TrustState::Verified {
            verified += 1;
        }
    }
    Ok(Some((verified, others)))
}

pub(crate) fn watch_identities(client: Client) -> mpsc::UnboundedReceiver<Vec<String>> {
    let (tx, rx) = mpsc::unbounded_channel();
    crate::support::runtime::spawn_detached(async move {
        let stream = match client.encryption().user_identities_stream().await {
            Ok(stream) => stream,
            Err(error) => {
                tracing::debug!(%error, "failed to watch identities");
                return;
            }
        };
        let mut stream = std::pin::pin!(stream);
        while let Some(Some(batch)) =
            crate::support::runtime::unless_closed(&tx, stream.next()).await
        {
            let users: Vec<String> = (batch.new.keys().chain(batch.changed.keys()))
                .map(ToString::to_string)
                .collect();
            if !users.is_empty() && tx.send(users).is_err() {
                break;
            }
        }
    });
    rx
}

pub(crate) async fn user_trust(
    client: &Client,
    user_id: &UserId,
) -> Result<UserTrust, EncryptionError> {
    let encryption = client.encryption();
    let state = trust_state(client, user_id).await?;
    let own = client.device_id();
    let is_own_user = client.user_id() == Some(user_id);
    let mut devices: Vec<UserDevice> = encryption
        .get_user_devices(user_id)
        .await
        .map_err(EncryptionError::new)?
        .devices()
        .filter(|device| !device.is_deleted() && !device.is_dehydrated())
        .map(|device| UserDevice {
            id: device.device_id().to_string(),
            name: device
                .display_name()
                .map(super::clean_name)
                .unwrap_or_default(),
            verified: device.is_verified(),
            current: is_own_user && own == Some(device.device_id()),
        })
        .collect();
    order_devices(&mut devices);
    Ok(UserTrust { state, devices })
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::user_id;
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use matrix_sdk_test::async_test;

    use super::*;

    #[async_test]
    async fn test_unknown_person_no_identity() {
        let (_server, client) = crate::test_support::mock_client().await;

        let trust = user_trust(&client, user_id!("@bob:localhost"))
            .await
            .expect("a read of the store");
        assert_eq!(trust.state, TrustState::NoIdentity);
        assert!(trust.devices.is_empty());
    }

    // Every count on an unverified device is zero, which would read as "nobody".
    #[async_test]
    async fn test_unverified_device_counts_nobody() {
        use matrix_sdk::ruma::room_id;

        let server = MatrixMockServer::new().await;
        let room =
            crate::test_support::mock_plain_room(&server, room_id!("!count:localhost")).await;
        room.mark_members_synced();
        assert_eq!(verified_people(&room).await.expect("a read"), None);
    }

    #[async_test]
    async fn test_identity_watch_waits() {
        let (_server, client) = crate::test_support::mock_client().await;
        let mut rx = watch_identities(client);
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(rx.try_recv().is_err() && !rx.is_closed(), "waits");
    }
}
