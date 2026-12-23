use gettextrs::gettext;
use matrix_sdk::Room;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reply {
    Join { stamp: u64 },
    Decline,
}

impl Reply {
    pub(crate) fn of_click(accept: bool) -> Self {
        if accept {
            Self::Join {
                stamp: crate::support::generation::start_open(),
            }
        } else {
            Self::Decline
        }
    }

    fn accepts(self) -> bool {
        matches!(self, Self::Join { .. })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    Parental,
    Failed(String),
}

from_panicked!(Refused, |panicked| Self::Failed(panicked.to_string()));

/// Call on the main context only.
pub(crate) async fn respond(room: Room, reply: Reply) -> Result<(), Refused> {
    let room_id = room.room_id().to_owned();
    crate::support::runtime::spawn_tokio_try(write(room, reply.accepts())).await?;
    crate::models::refilter_dropped_invites();
    if let Reply::Join { stamp } = reply {
        crate::application::open_room_when_done(room_id.as_str(), stamp);
    }
    Ok(())
}

async fn write(room: Room, accept: bool) -> Result<(), Refused> {
    // The auto-decline can fail, or the invite can predate the limit.
    if accept && !crate::matrix::invite_permission::may_accept(&room).await {
        tracing::info!("Parental Controls refused accepting an invite");
        return Err(Refused::Parental);
    }
    let result = if accept {
        crate::matrix::join_room(&room).await
    } else {
        crate::matrix::leave_room(&room).await
    };
    result.map_err(|error| {
        tracing::warn!(%error, accept, "failed to answer invite");
        Refused::Failed(error.to_string())
    })
}

pub(crate) fn failure(accept: bool, why: &Refused) -> String {
    if *why == Refused::Parental {
        crate::support::parent_prompt::refusal_text()
    } else if accept {
        gettext("Couldn't join the room")
    } else {
        gettext("Couldn't decline the invite")
    }
}

#[cfg(test)]
mod tests {

    use matrix_sdk_test::async_test;

    use super::Reply;

    #[test]
    fn join_click_starts_open() {
        let before = crate::support::generation::start_open();
        assert_eq!(Reply::of_click(false), Reply::Decline);
        assert!(crate::support::generation::is_latest_open(before));
        let Reply::Join { stamp } = Reply::of_click(true) else {
            panic!("expected a join");
        };
        assert!(!crate::support::generation::is_latest_open(before));
        assert!(crate::support::generation::is_latest_open(stamp));
    }

    #[async_test]
    async fn test_refused_join_is_error() {
        let (_server, room) =
            crate::test_support::mock_server_room(matrix_sdk::ruma::room_id!("!inv:localhost"))
                .await;
        let failed = super::write(room.clone(), true).await.expect_err("refused");
        assert!(matches!(failed, super::Refused::Failed(_)));
        assert_ne!(
            super::failure(true, &failed),
            super::failure(false, &failed)
        );

        crate::support::parent_lock::hold(Some(crate::domain::parental::Settings::default()));
        let parental = super::write(room, true)
            .await
            .expect_err("a parent refuses");
        assert_eq!(parental, super::Refused::Parental);
        assert_eq!(super::failure(true, &parental), "Turned off by a parent");
        crate::support::parent_lock::hold(None);
    }
}
