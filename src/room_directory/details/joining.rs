use gettextrs::gettext;
use std::collections::HashSet;

use adw::prelude::*;

use super::{fact_row, section, Data};
use crate::domain::directory::facts::{joining, JoiningFacts};
use crate::room_directory::RoomDirectoryDialog;

impl RoomDirectoryDialog {
    pub(super) fn render_joining(&self, slot: &gtk::Box, data: &Data, joined: &HashSet<String>) {
        let content = section(slot, &gettext("Joining"));
        let facts = data.join_facts(joined);
        let summary = data.summary();
        let allowed_spaces = facts
            .allowed_rooms
            .iter()
            .map(|id| self.room_name(id).unwrap_or_else(|| id.clone()))
            .collect();
        let retention = data
            .read_state()
            .and_then(|state| state.retention)
            .map(|retention| crate::matrix::retention_line(Some(retention)));
        let lines = joining(&JoiningFacts {
            join_rule: facts.join_rule,
            allowed_spaces,
            in_allowed: facts.in_allowed_room(),
            encrypted: summary.map(|s| s.encrypted),
            world_readable: summary.map_or(data.room.world_readable, |s| s.world_readable),
            guest_can_join: summary.map_or(data.room.guest_can_join, |s| s.guest_can_join),
            retention,
        });
        for fact in lines {
            content.append(&fact_row(&fact.title, &fact.value));
        }
    }

    pub(crate) fn room_name(&self, room_id: &str) -> Option<String> {
        let client = self.client()?;
        let room = crate::matrix::room_by_id(&client, room_id)?;
        Some(crate::matrix::room_label(&room))
    }
}
