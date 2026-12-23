//! Quit asks first, as cutting an export off leaves decrypted files behind.

use gettextrs::gettext;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use adw::prelude::*;

const WAIT_STEP: std::time::Duration = std::time::Duration::from_millis(50);
const WAIT_STEPS: u32 = 60;

thread_local! {
    static RUNNING: RefCell<Vec<Arc<AtomicBool>>> = const { RefCell::new(Vec::new()) };
}

#[derive(Debug)]
pub(super) struct Running(Arc<AtomicBool>);

impl Running {
    pub(super) fn new(stop: &Arc<AtomicBool>) -> Self {
        RUNNING.with(|running| running.borrow_mut().push(Arc::clone(stop)));
        Self(Arc::clone(stop))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.with(|running| {
            running
                .borrow_mut()
                .retain(|stop| !Arc::ptr_eq(stop, &self.0));
        });
    }
}

pub(crate) fn count() -> usize {
    RUNNING.with(|running| running.borrow().len())
}

fn stop_all() {
    RUNNING.with(|running| {
        for stop in running.borrow().iter() {
            stop.store(true, Ordering::Relaxed);
        }
    });
}

pub(crate) fn before_quit(parent: Option<&gtk::Widget>, quit: impl FnOnce() + 'static) {
    let exports = count();
    if exports == 0 {
        quit();
        return;
    }
    crate::support::widgets::confirm_dialog(
        &gettext("Stop Export?"),
        &crate::support::i18n::ngettext(
            "An export is running. Quitting stops it and removes partial files.",
            "{n} exports are running. Quitting stops them and removes partial files.",
            exports,
        ),
        &gettext("Stop and Quit"),
        adw::ResponseAppearance::Destructive,
        move || stop_and_wait(quit),
    )
    .present(parent);
}

pub(crate) fn stop_then(quit: impl FnOnce() + 'static) {
    if count() == 0 {
        quit();
    } else {
        stop_and_wait(quit);
    }
}

fn stop_and_wait(quit: impl FnOnce() + 'static) {
    stop_all();
    let quit = std::cell::Cell::new(Some(quit));
    let mut steps = 0;
    glib::timeout_add_local(WAIT_STEP, move || {
        steps += 1;
        if count() > 0 && steps < WAIT_STEPS {
            return glib::ControlFlow::Continue;
        }
        if let Some(quit) = quit.take() {
            quit();
        }
        glib::ControlFlow::Break
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_export_receives_stop() {
        let stop = Arc::new(AtomicBool::new(false));
        let before = count();
        let running = Running::new(&stop);
        assert_eq!(count(), before + 1);
        stop_all();
        assert!(stop.load(Ordering::Relaxed));
        drop(running);
        assert_eq!(count(), before);
    }

    #[test]
    fn quit_without_export_runs_now() {
        let done = std::rc::Rc::new(std::cell::Cell::new(false));
        let seen = done.clone();
        before_quit(None, move || seen.set(true));
        assert!(done.get());
    }
}
