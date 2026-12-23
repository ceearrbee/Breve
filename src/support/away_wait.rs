//! Compositors such as `WSLg` make a popup its own window and briefly focus it. The click on the
//! popup arrives first.

use std::time::Duration;

use glib::prelude::*;

pub(crate) const AWAY_WAIT: Duration = Duration::from_millis(300);

pub(crate) fn after_wait<T: ObjectType>(
    object: &T,
    still_away: impl Fn() -> bool + 'static,
    then: impl FnOnce(T) + 'static,
) {
    let weak = object.downgrade();
    glib::timeout_add_local_once(AWAY_WAIT, move || {
        if let Some(object) = weak.upgrade().filter(|_| still_away()) {
            then(object);
        }
    });
}
