use adw::prelude::*;
use adw::subclass::prelude::*;

use crate::chat::ChatView;
use crate::dialogs::encryption_explained::learn_button;
use crate::domain::trust_text::{self, RoomLock, Topic};
use crate::models::RoomObject;

impl ChatView {
    pub(in crate::chat) fn setup_encryption_badge(&self) {
        let popover = self.imp().lock_popover.get();
        popover.connect_show(weak!(self as view, move |_| view.load_verified_line()));
        let learn = learn_button(Topic::Rooms);
        learn.set_halign(gtk::Align::Start);
        learn.connect_clicked(weak!(popover, move |_| popover.popdown()));
        self.imp().lock_box.append(&learn);
    }

    pub(in crate::chat) fn show_lock(&self, lock: RoomLock) {
        let imp = self.imp();
        imp.lock.set(lock);
        let (Some(label), Some(meaning)) = (lock.label(), lock.meaning()) else {
            imp.lock_popover.popdown();
            imp.lock_button.set_visible(false);
            return;
        };
        imp.lock_button
            .set_icon_name(lock.icon().unwrap_or_default());
        imp.lock_meaning.set_label(&meaning);
        imp.lock_button.set_tooltip_text(Some(&label));
        imp.lock_button
            .update_property(&[gtk::accessible::Property::Label(&label)]);
        imp.lock_button.set_visible(true);
    }

    fn load_verified_line(&self) {
        let imp = self.imp();
        imp.lock_verified.set_visible(false);
        let room = imp.room.borrow().as_ref().and_then(RoomObject::room);
        let Some(room) = room.filter(|_| imp.lock.get() == RoomLock::Encrypted) else {
            return;
        };
        crate::support::widgets::on_tokio_ok(
            self,
            async move { crate::matrix::verified_people(&room).await },
            |view, counts| match counts {
                Ok(counts) => view
                    .show_verified_line(counts.and_then(|(verified, others)| {
                        trust_text::verified_line(verified, others)
                    })),
                Err(error) => tracing::debug!(%error, "failed to count verified people"),
            },
        );
    }

    pub(in crate::chat) fn show_verified_line(&self, line: Option<String>) {
        let label = &self.imp().lock_verified;
        label.set_visible(line.is_some());
        label.set_label(&line.unwrap_or_default());
    }
}
