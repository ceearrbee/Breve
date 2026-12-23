use adw::subclass::prelude::*;
use gettextrs::gettext;
use gtk::prelude::*;
use gtk::{gdk, gio};

impl super::RoomRow {
    pub(super) fn accept_dropped_files(&self) {
        let drop = gtk::DropTarget::new(glib::Type::INVALID, gdk::DragAction::COPY);
        drop.set_types(&[gdk::FileList::static_type(), gio::File::static_type()]);
        drop.connect_enter(glib::clone!(
            #[weak(rename_to = row)]
            self,
            #[upgrade_or]
            gdk::DragAction::empty(),
            move |_, _, _| {
                let takes = row
                    .imp()
                    .bound_room
                    .borrow()
                    .as_ref()
                    .is_some_and(|room| !room.is_invite() && !room.is_space());
                if !takes {
                    return gdk::DragAction::empty();
                }
                row.add_css_class("room-drop-target");
                gdk::DragAction::COPY
            }
        ));
        drop.connect_leave(weak!(self as row, move |_| row
            .remove_css_class("room-drop-target")));
        drop.connect_drop(glib::clone!(
            #[weak(rename_to = row)]
            self,
            #[upgrade_or]
            false,
            move |_, value, _, _| {
                row.remove_css_class("room-drop-target");
                let chosen = if let Ok(list) = value.get::<gdk::FileList>() {
                    crate::support::files::chosen_of_files(&list.files())
                } else if let Ok(file) = value.get::<gio::File>() {
                    vec![crate::support::files::Chosen::of(&file)]
                } else {
                    return false;
                };
                let Some(room_id) = row
                    .imp()
                    .bound_room
                    .borrow()
                    .as_ref()
                    .map(crate::models::RoomObject::room_id)
                else {
                    return false;
                };
                crate::application::open_room_now_from(&row, &room_id);
                // Opening creates the tab, possibly after a lookup, so the files wait for it.
                attach_when_open(row.downgrade(), room_id, chosen);
                true
            }
        ));
        self.add_controller(drop);
    }
}

const LOOK_EVERY: std::time::Duration = std::time::Duration::from_millis(100);
const LOOKS: u8 = 50;

fn attach_when_open(
    row: glib::WeakRef<super::RoomRow>,
    room_id: String,
    chosen: Vec<crate::support::files::Chosen>,
) {
    let mut chosen = Some(chosen);
    let mut left = LOOKS;
    glib::timeout_add_local(LOOK_EVERY, move || {
        left = left.saturating_sub(1);
        let tab = crate::application::instance()
            .and_then(|app| crate::chat_window::room_tab_anywhere(&app.windows(), &room_id, None));
        if let Some((_, tab)) = tab {
            if let Some(files) = chosen.take() {
                tab.chat_view().attach_dropped(files);
            }
            return glib::ControlFlow::Break;
        }
        if left == 0 {
            if let Some(row) = row.upgrade() {
                crate::support::widgets::toast_near(
                    &row,
                    &gettext("The conversation didn't open, so nothing was sent"),
                );
            }
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
}
