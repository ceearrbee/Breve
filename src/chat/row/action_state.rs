use super::*;
use crate::chat::helpers::{can_bot_ban, can_delete_message, mute_offer, pin_offer};

impl ChatRow {
    pub(super) fn refresh_delete_action(&self, item: &TimelineItemObject) {
        let delete = can_delete_message(
            item.kind(),
            item.can_delete(),
            self.imp().power.can_redact_others(),
            !item.event_id().is_empty(),
        );
        if item.earlier() {
            self.set_offers(super::Offers::earlier(item.kind()));
            return;
        }
        if item.kind() == crate::models::ItemKind::Technical {
            self.set_offers(super::Offers::technical(
                crate::settings::SHOW_MESSAGE_SOURCE.get() && crate::support::advanced::shown(),
                item.tech_group_count(),
                item.tech_expanded(),
            ));
            return;
        }
        self.set_offers(super::Offers::of(item.kind(), item.can_edit(), delete));
    }

    pub(in crate::chat) fn refresh_bot_ban_action(&self, item: &TimelineItemObject) {
        use crate::moderation::bot::{list, offers, BotAction};
        let imp = self.imp();
        let can_ban = imp.power.can_ban();
        let room_id = imp
            .room
            .borrow()
            .as_ref()
            .map(|room| room.room_id().to_string());
        let on = |takes: &dyn Fn(&str) -> bool| {
            let enabled = can_ban && room_id.as_deref().is_some_and(takes);
            can_bot_ban(
                item.kind(),
                &item.sender_id(),
                &imp.own_user_id.borrow(),
                can_ban,
                !item.event_id().is_empty(),
                enabled,
            )
        };
        self.set_row_action("bot-ban", on(&|id| offers(id, BotAction::Ban)));
        self.set_row_action("bot-kick", on(&|id| offers(id, BotAction::Kick)));
        self.set_row_action("list-ban", on(&list::has_list));
    }

    pub(in crate::chat) fn refresh_mute_action(&self, item: &TimelineItemObject) {
        let state = self.imp().power.mute_of(&item.sender_id());
        let (mute, unmute) = mute_offer(item.kind(), !item.event_id().is_empty(), state);
        self.set_row_action("mute-sender", mute);
        self.set_row_action("unmute-sender", unmute);
    }

    pub(in crate::chat) fn refresh_pin_action(&self, item: &TimelineItemObject) {
        let event_id = item.event_id();
        let can_pin = self.imp().power.can_pin();
        let pinned = self.imp().room.borrow().as_ref().is_some_and(|room| {
            room.pinned_event_ids()
                .unwrap_or_default()
                .iter()
                .any(|id| id.as_str() == event_id)
        });
        let (pin, unpin) = pin_offer(!event_id.is_empty(), can_pin, pinned);
        self.set_row_action("pin", pin);
        self.set_row_action("unpin", unpin);
    }

    /// `action_set_enabled` skips the inserted `row` group.
    pub(in crate::chat) fn set_row_action(&self, name: &str, enabled: bool) {
        if let Some(action) = self
            .imp()
            .row_actions
            .get()
            .and_then(|group| crate::support::actions::simple_action(group, name))
        {
            action.set_enabled(enabled);
        }
    }
}
