#[cfg(test)]
mod coverage;
mod figure;
#[cfg(test)]
pub(crate) mod figures;
mod learn;
mod pages;
mod parse;
mod view;

use std::cell::RefCell;

use adw::prelude::*;

thread_local! {
    static OPEN: RefCell<Option<glib::WeakRef<adw::Window>>> = const { RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn has_target(page: &str, section: &str) -> bool {
    pages::find(page).is_some_and(|found| {
        section.is_empty()
            || found
                .blocks
                .iter()
                .any(|block| matches!(block, parse::Block::Heading { id, .. } if id == section))
    })
}

#[cfg(test)]
pub(crate) fn window_on(target: &str) -> adw::Window {
    let window = view::build();
    view::show(&window, target);
    window
}

pub(crate) fn present(parent: Option<&gtk::Window>, target: Option<&str>) {
    let open = OPEN.with(|slot| slot.borrow().as_ref().and_then(glib::WeakRef::upgrade));
    let window = open.unwrap_or_else(|| {
        let window = view::build();
        OPEN.with(|slot| slot.replace(Some(window.downgrade())));
        window
    });
    // Joins the application, so a toast for an action from Help shows in Help and the window is
    // fitted on screen.
    crate::support::platform::join_application(&window, parent);
    view::show(&window, target.unwrap_or(learn::ID));
    window.present();
}

#[cfg(test)]
mod tests {
    use super::*;

    // A child window is a dialog to a window manager, which then won't tile or maximize it.
    #[test]
    fn manual_is_own_window() {
        skip_without_gtk!();
        let app = crate::test_support::test_app();
        let parent = gtk::ApplicationWindow::new(&app);
        present(Some(parent.upcast_ref()), None);
        let window = OPEN
            .with(|slot| slot.borrow().as_ref().and_then(glib::WeakRef::upgrade))
            .expect("the manual");
        assert!(window.transient_for().is_none());
        assert_eq!(window.application(), Some(app.upcast()));
        window.destroy();
        parent.destroy();
    }
}
