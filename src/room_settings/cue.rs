use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;

use super::RoomSettingsWindow;
use crate::models::RoomObject;

impl RoomSettingsWindow {
    pub(super) fn build_cue_row(&self) {
        let imp = self.imp();
        let row = crate::shell::cue_row::cue_row(
            &gettext("Message sound"),
            &gettext("The sound played for a message in this room"),
            &gettext("Default"),
            None,
        );
        imp.sound_group.add(&row);
        row.connect_selected_notify(
            weak!(self as window, move |row| window.apply_cue(row.selected()))
        );
        imp.cue_row.replace(Some(row));
    }

    pub(super) fn show_cue(&self, room_id: &str) {
        let imp = self.imp();
        let Some(row) = imp.cue_row.borrow().clone() else {
            return;
        };
        let stored = crate::settings::ROOM_SOUND.get(room_id);
        imp.populating.set(true);
        row.set_selected(crate::shell::cue_row::selected_cue(stored.as_deref()));
        imp.populating.set(false);
    }

    fn apply_cue(&self, position: u32) {
        let imp = self.imp();
        if imp.populating.get() {
            return;
        }
        let Some(room) = imp.room.borrow().as_ref().map(RoomObject::room_id) else {
            return;
        };
        crate::settings::ROOM_SOUND.set(&room, crate::shell::cue_row::cue_at(position));
    }
}
