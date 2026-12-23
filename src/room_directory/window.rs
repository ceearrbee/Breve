use adw::prelude::*;
use adw::subclass::prelude::*;

use super::RoomDirectoryDialog;

pub(crate) const MIN_SIZE: (i32, i32) = (360, 480);
pub(crate) const DEFAULT_SIZE: (i32, i32) = (crate::support::dialog::BROWSER_WIDTH, 720);

/// An axis of 0 or less was never saved and uses [`DEFAULT_SIZE`].
pub(crate) fn kept_size(width: i32, height: i32) -> (i32, i32) {
    let axis = |kept: i32, default: i32, min: i32| if kept <= 0 { default } else { kept.max(min) };
    (
        axis(width, DEFAULT_SIZE.0, MIN_SIZE.0),
        axis(height, DEFAULT_SIZE.1, MIN_SIZE.1),
    )
}

pub(crate) fn close_open() {
    if let Some(window) = crate::support::one_window::find::<RoomDirectoryDialog>(super::KEY) {
        crate::support::one_window::close_with_dialogs(&window);
    }
}

pub(crate) fn is_showing_all(wide: bool, asked: bool) -> bool {
    wide || asked
}

impl RoomDirectoryDialog {
    pub(super) fn setup_window(&self) {
        self.set_size_request(MIN_SIZE.0, MIN_SIZE.1);
        let (width, height) = kept_size(
            crate::settings::ROOM_DIRECTORY_WIDTH.get(),
            crate::settings::ROOM_DIRECTORY_HEIGHT.get(),
        );
        self.set_default_size(width, height);
        self.connect_close_request(|window| {
            if !window.is_maximized() {
                let (width, height) = window.default_size();
                let (width, height) = kept_size(width, height);
                crate::settings::ROOM_DIRECTORY_WIDTH.set(width);
                crate::settings::ROOM_DIRECTORY_HEIGHT.set(height);
            }
            glib::Propagation::Proceed
        });
        let wide = &*self.imp().wide_breakpoint;
        wide.connect_apply(weak!(self as dialog, move |_| dialog.set_wide(true)));
        wide.connect_unapply(weak!(self as dialog, move |_| dialog.set_wide(false)));
    }

    pub(crate) fn is_wide(&self) -> bool {
        self.imp().wide.get()
    }

    pub(crate) fn set_wide(&self, wide: bool) {
        if self.imp().wide.replace(wide) != wide && self.data().is_some() {
            self.render_all();
        }
    }
}

#[cfg(test)]
mod tests;
