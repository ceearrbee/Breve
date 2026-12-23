use adw::prelude::*;
use matrix_sdk::ruma::OwnedUserId;
use matrix_sdk::Room;

/// A kick is how the spec refuses a knock. `settled` gets `false` if someone answered first and no
/// request went out.
pub(super) fn connect_knock_response<W: glib::object::ObjectType>(
    button: &gtk::Button,
    owner: &W,
    room: &Room,
    user_id: &OwnedUserId,
    invite: bool,
    settled: impl Fn(&W, bool) + 'static,
) {
    let (room, user_id) = (room.clone(), user_id.clone());
    if invite {
        // Connected first, so a refusal stops the click before the buttons turn off.
        button.connect_clicked(|button| {
            if crate::support::parent_prompt::refuses(
                Some(button.upcast_ref()),
                crate::domain::parental::Limit::NewConversations,
                weak!(button, move || button.emit_clicked()),
            ) {
                button.stop_signal_emission_by_name("clicked");
            }
        });
    }
    super::connect_response_click(
        button,
        owner,
        move || {
            let (room, user_id) = (room.clone(), user_id.clone());
            async move {
                if invite {
                    crate::matrix::accept_knock(&room, &user_id)
                        .await
                        .map(|()| true)
                } else {
                    crate::matrix::withdraw(&room, &user_id).await
                }
            }
        },
        settled,
        if invite {
            "letting a knocking person in failed"
        } else {
            "refusing a knock failed"
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parent_limit_stops_letting_in() {
        skip_without_gtk!();
        let (_runtime, _server, room) = crate::test_support::mock_room();
        let user = matrix_sdk::ruma::owned_user_id!("@bob:localhost");
        let row = adw::ActionRow::new();
        let (accept, decline) = (gtk::Button::new(), gtk::Button::new());
        connect_knock_response(&accept, &row, &room, &user, true, |_, _| {});
        connect_knock_response(&decline, &row, &room, &user, false, |_, _| {});
        crate::support::parent_lock::hold(Some(crate::domain::parental::Settings::default()));
        crate::support::parent_lock::lock();
        accept.emit_clicked();
        assert!(accept.is_sensitive(), "nothing was sent");
        decline.emit_clicked();
        assert!(!decline.is_sensitive(), "declining needs no parent");
        crate::support::parent_lock::hold(None);
    }
}
