use matrix_sdk::ruma::{OwnedRoomId, RoomId};
use matrix_sdk::Room;
use tokio::sync::mpsc::UnboundedSender;

use crate::matrix::invite_permission::Screened;

#[derive(Default)]
pub(super) struct InviteArrivals {
    known: std::collections::HashSet<OwnedRoomId>,
}

impl InviteArrivals {
    pub(super) fn observe(&mut self, room: &RoomId, invited: bool, loaded: bool) -> bool {
        if !invited {
            self.known.remove(room);
            return false;
        }
        self.known.insert(room.to_owned()) && loaded
    }

    // `Some(fresh)` for an invite not screened yet.
    pub(super) fn claim(&mut self, room: &RoomId, loaded: bool) -> Option<bool> {
        self.known.insert(room.to_owned()).then_some(loaded)
    }

    pub(super) fn screen(
        &mut self,
        room: &Room,
        loaded: bool,
        notif_tx: &UnboundedSender<super::NotifCommand>,
    ) -> bool {
        let Some(settings) = crate::support::parent_lock::current()
            .filter(|settings| settings.blocks(crate::domain::parental::Limit::Invites))
        else {
            return false;
        };
        if let Some(fresh) = self.claim(room.room_id(), loaded) {
            let notif_tx = notif_tx.clone();
            let room = room.clone();
            tokio::spawn(async move {
                let screened =
                    crate::matrix::invite_permission::decline_if_refused(&room, &settings).await;
                if fresh && screened == Screened::Allowed {
                    super::spawn_notice(&notif_tx, room, |room| async move {
                        super::notifications::invite_notification(
                            &room,
                            super::notifications::layout::Layout::current(),
                        )
                        .await
                    });
                }
            });
        }
        true
    }
}
