use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;

use super::ChatView;
use crate::models::RoomObject;

impl ChatView {
    pub(super) fn watch_banners(&self, room: &matrix_sdk::Room) {
        self.watch_successor(room.clone());
        self.watch_removal(room.clone());
        self.watch_identity_changes(room.clone());
    }

    pub(super) fn watch_successor(&self, room: matrix_sdk::Room) {
        self.show_successor(false);
        let handle = crate::support::runtime::drive(
            self,
            async move { crate::matrix::watch_successor(room) },
            |view, successor| view.show_successor(successor.is_some()),
        );
        super::imp::rewatch(&self.imp().notices.successor_watch, handle);
    }

    pub(super) fn show_successor(&self, replaced: bool) {
        let card = self.imp().successor_card.get();
        if replaced {
            card.set_icon_name(Some("go-next-symbolic"));
            card.set_title(&gettext("This room has been upgraded"));
            card.set_subtitle(Some(&gettext("Earlier messages remain readable above.")));
            card.set_button_label(Some(&gettext("Go to New Room")));
            card.set_suggested(true);
        }
        card.set_revealed(replaced);
        self.sync_composer_bar();
    }

    /// Another user wrote the tombstone, so an unjoined new room is named in a question before
    /// joining.
    pub(super) fn go_to_successor(&self) {
        let Some(room) = self.imp().room.borrow().as_ref().and_then(RoomObject::room) else {
            return;
        };
        self.imp().successor_card.set_sensitive(false);
        crate::support::widgets::on_tokio(
            self,
            async move { crate::matrix::successor_facts(&room).await },
            move |view, facts| {
                view.imp().successor_card.set_sensitive(true);
                let Ok(Some(facts)) = facts else { return };
                if facts.joined {
                    view.join_successor();
                    return;
                }
                view.ask_to_join_successor(&facts);
            },
        );
    }

    fn ask_to_join_successor(&self, facts: &crate::matrix::LinkFacts) {
        let words = crate::domain::room_link::follow_words(
            crate::domain::room_link::Direction::Next,
            facts.name.as_deref(),
            facts.server.as_deref(),
            facts.members,
        );
        let dialog = crate::support::widgets::confirm_dialog(
            &words.heading,
            &words.body,
            &words.verb,
            adw::ResponseAppearance::Suggested,
            weak!(self as view, move || view.join_successor()),
        );
        crate::support::parent_prompt::when_allowed(
            self.upcast_ref(),
            crate::domain::parental::Limit::Joining,
            weak!(self as view, move || dialog.present(Some(&view))),
        );
    }

    // A thread or another room in the view by then keeps its composer.
    fn carry_draft_to(&self, old: &str, new_room: &str) {
        let composer = self.imp().thread_root.borrow().is_none()
            && self
                .imp()
                .room
                .borrow()
                .as_ref()
                .is_some_and(|room| room.room_id() == old);
        if composer {
            self.save_draft();
        }
        if super::drafts::move_room_draft(old, new_room) && composer {
            self.restore_draft("");
        }
    }

    fn join_successor(&self) {
        let Some(room) = self.imp().room.borrow().as_ref().and_then(RoomObject::room) else {
            return;
        };
        let old_room = room.room_id().to_string();
        self.imp().successor_card.set_sensitive(false);
        // The click starts the work, so a pending lookup of a hit is stale.
        let stamp = crate::support::generation::start_open();
        crate::support::widgets::on_tokio_try(
            self,
            async move { crate::matrix::follow_successor(&room).await },
            move |view, result| {
                view.imp().successor_card.set_sensitive(true);
                match result {
                    Ok(Some(room_id)) => {
                        view.carry_draft_to(&old_room, room_id.as_str());
                        crate::application::open_room_from(view, room_id.as_str(), stamp);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        tracing::warn!(%error, "failed to join new room");
                        crate::support::widgets::toast_near(
                            view,
                            &gettext("Breve couldn't join the new room"),
                        );
                    }
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use adw::prelude::*;
    use adw::subclass::prelude::*;

    #[test]
    fn successor_join_needs_parent() {
        skip_without_gtk!();
        let (view, _asked) = crate::chat::tests::view_with_command();
        let host = adw::Window::builder().content(&view).build();
        host.present();
        let facts = crate::matrix::LinkFacts {
            name: None,
            server: None,
            members: None,
            joined: false,
        };
        crate::support::parent_lock::hold(Some(crate::domain::parental::Settings::default()));
        crate::support::parent_lock::lock();
        view.ask_to_join_successor(&facts);
        assert!(host.visible_dialog().is_none(), "joining is blocked");
        crate::support::parent_lock::hold(None);
        view.ask_to_join_successor(&facts);
        assert!(host.visible_dialog().is_some());
        host.destroy();
    }

    #[test]
    fn successor_card_replaces_message_box() {
        skip_without_gtk!();
        let (view, _asked) = crate::chat::tests::view_with_command();
        let imp = view.imp();
        view.show_successor(true);
        assert!(imp.successor_card.is_revealed());
        assert_eq!(
            imp.successor_card.button_label().as_deref(),
            Some("Go to New Room")
        );
        assert!(!imp.composer_bar.property::<bool>("visible"));
        view.show_successor(false);
        assert!(!imp.successor_card.is_revealed());
        assert!(imp.composer_bar.property::<bool>("visible"));
    }
}
