use gettextrs::gettext;
use std::rc::Rc;

use adw::prelude::*;
use matrix_sdk::Room;

use super::AttachmentDetails;
use crate::matrix::RoomFile;

const HEIGHT: i32 = 560;

pub(crate) fn present(parent: &impl IsA<gtk::Widget>, room: &Room, file: &RoomFile) {
    let dialog = build(room, file);
    dialog.present(Some(parent.as_ref()));
}

fn build(room: &Room, file: &RoomFile) -> adw::Dialog {
    let pane = AttachmentDetails::new();
    pane.set_file(room, Some(file));
    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(&adw::WindowTitle::new(
        &gettext("Details"),
        &file.file_name,
    )));
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&pane.scrolled()));
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&toolbar));
    let dialog = adw::Dialog::builder()
        .title(gettext("Details"))
        .content_width(crate::support::dialog::FORM_WIDTH)
        .content_height(HEIGHT)
        .child(&toasts)
        .build();
    let (weak, room_id) = (dialog.downgrade(), room.room_id().to_string());
    pane.set_on_show(move |event_id| {
        if let Some(dialog) = weak.upgrade() {
            dialog.close();
        }
        super::show_message(&room_id, event_id);
    });
    crate::support::dialog::close_on_ctrl_w(&dialog);
    // The dialog owns the pane, and the pane's buttons hold only weak references.
    hold(&dialog, pane);
    dialog
}

// A narrow window shows a dialog as a bottom sheet, so release the pane on `closed`, not
// `unrealize`.
fn hold(dialog: &adw::Dialog, pane: Rc<AttachmentDetails>) {
    let held = std::cell::RefCell::new(Some(pane));
    dialog.connect_closed(move |_| drop(held.borrow_mut().take()));
}
