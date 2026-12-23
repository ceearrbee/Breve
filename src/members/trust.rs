use adw::subclass::prelude::*;
use gtk::prelude::*;
use matrix_sdk::Room;

use super::MembersView;
use crate::models::IdentityObject;

impl MembersView {
    pub(super) fn watch_trust(&self, room: &Room) {
        let (view, room) = (self.downgrade(), room.clone());
        let mut batches = crate::matrix::watch_identities(room.client());
        let watch = glib::spawn_future_local(async move {
            while let Some(users) = batches.recv().await {
                let Some(view) = view.upgrade() else { return };
                view.reread_trust(&room, &users);
            }
        });
        if let Some(old) = self.imp().trust_watch.replace(Some(watch)) {
            old.abort();
        }
    }

    // Trust in anyone rests on the user's own identity, so a change to it rereads every member.
    fn reread_trust(&self, room: &Room, users: &[String]) {
        let everyone = users.iter().any(|user| room.own_user_id() == user.as_str());
        let Some(store) = self.imp().store.get() else {
            return;
        };
        for person in store.iter::<IdentityObject>().flatten() {
            for account in person.accounts() {
                if everyone || users.contains(&account.user_id()) {
                    account.read_trust(room);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::row;
    use super::super::tests::identity_from_accounts;
    use super::*;
    use crate::domain::user_trust::TrustState;

    #[test]
    fn shield_only_on_single_account() {
        skip_without_gtk!();
        let person = identity_from_accounts(&[("@alice:example.org", "Alice", 0)]);
        let member = person.primary().expect("one account");
        let row = row::MemberRow::default();
        row.bind_member_identity(&person, None, &MembersView::default());
        let icon = row.imp().trust_icon.get();
        assert!(!icon.get_visible(), "unknown person unmarked");
        member.set_trust(TrustState::Verified);
        assert!(icon.get_visible() && icon.has_css_class("success"));
        assert_eq!(icon.tooltip_text().as_deref(), Some("Verified"));
        member.set_trust(TrustState::WasVerified);
        assert!(icon.has_css_class("warning") && !icon.has_css_class("success"));
        member.set_trust(TrustState::Unverified);
        assert!(!icon.get_visible());
        member.set_trust(TrustState::Verified);
        row.unbind();

        let group = identity_from_accounts(&[
            ("@alice:example.org", "Alice", 0),
            ("@alice:other.org", "Alice", 0),
        ]);
        let primary = group.primary().expect("two accounts");
        primary.set_trust(TrustState::Verified);
        row.bind_member_identity(&group, None, &MembersView::default());
        assert!(!icon.get_visible(), "no shield on group");
    }

    fn mock_room() -> (matrix_sdk::test_utils::mocks::MatrixMockServer, Room) {
        glib::MainContext::default().block_on(crate::test_support::on_runtime(async {
            let server = matrix_sdk::test_utils::mocks::MatrixMockServer::new().await;
            let id = matrix_sdk::ruma::room_id!("!trust:localhost");
            let room = crate::test_support::mock_plain_room(&server, id).await;
            (server, room)
        }))
    }

    #[test]
    fn bound_row_reads_trust() {
        skip_without_gtk!();
        let (_server, room) = mock_room();
        let person = identity_from_accounts(&[("@alice:example.org", "Alice", 0)]);
        let member = person.primary().expect("one account");
        member.set_trust(TrustState::Verified);
        let row = row::MemberRow::default();
        row.bind_member_identity(&person, Some(room), &MembersView::default());
        assert!(crate::test_support::pump_until(
            || member.trust() == TrustState::NoIdentity
        ));
    }

    #[test]
    fn loaded_room_watches_trust() {
        skip_without_gtk!();
        let (_server, room) = mock_room();
        let view = MembersView::default();
        view.load(&crate::models::RoomObject::new(&room));
        assert!(view.imp().trust_watch.borrow().is_some());
    }

    #[test]
    fn identity_change_rereads_second_account() {
        skip_without_gtk!();
        let (_server, room) = mock_room();
        let person = identity_from_accounts(&[
            ("@alice:example.org", "Alice", 0),
            ("@alice:other.org", "Alice", 0),
        ]);
        let view = MembersView::default();
        view.imp().store.get().expect("a store").append(&person);
        let accounts = person.accounts();
        for account in &accounts {
            account.set_trust(TrustState::Verified);
        }
        let second = accounts.last().expect("two accounts");
        view.reread_trust(&room, &[second.user_id()]);
        assert!(crate::test_support::pump_until(
            || second.trust() == TrustState::NoIdentity
        ));
        assert_eq!(accounts[0].trust(), TrustState::Verified, "others kept");
    }

    #[test]
    fn own_identity_change_rereads_everyone() {
        skip_without_gtk!();
        let (_server, room) = mock_room();
        let person = identity_from_accounts(&[("@alice:example.org", "Alice", 0)]);
        let member = person.primary().expect("one account");
        member.set_trust(TrustState::Verified);
        let view = MembersView::default();
        view.imp().store.get().expect("a store").append(&person);
        view.reread_trust(&room, &[room.own_user_id().to_string()]);
        assert!(crate::test_support::pump_until(
            || member.trust() == TrustState::NoIdentity
        ));
    }
}
