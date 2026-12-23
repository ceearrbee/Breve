use super::*;

pub(crate) fn instance() -> Option<MatrixClientApplication> {
    gio::Application::default().and_downcast::<MatrixClientApplication>()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Signal {
    Profile,
    Contacts,
    Identities,
    Unread,
    InterfaceScale,
    SpaceOrder,
    Drafts,
    DraftChanged,
    Knocks,
    MediaPreview,
    Connection,
    Clock,
    Look,
    Update,
}

impl Signal {
    pub(super) const ALL: [Self; 14] = [
        Self::Profile,
        Self::Contacts,
        Self::Identities,
        Self::Unread,
        Self::InterfaceScale,
        Self::SpaceOrder,
        Self::Drafts,
        Self::DraftChanged,
        Self::Knocks,
        Self::MediaPreview,
        Self::Connection,
        Self::Clock,
        Self::Look,
        Self::Update,
    ];

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Profile => "profile-changed",
            Self::Contacts => "contacts-changed",
            Self::Identities => "identities-changed",
            Self::Unread => "unread-changed",
            Self::InterfaceScale => "interface-scale-changed",
            Self::SpaceOrder => "space-order-changed",
            Self::Drafts => "drafts-loaded",
            Self::DraftChanged => "draft-changed",
            Self::Knocks => "requests-changed",
            Self::MediaPreview => "media-preview-changed",
            Self::Connection => "connection-changed",
            Self::Clock => "clock-changed",
            Self::Look => "look-changed",
            Self::Update => "update-changed",
        }
    }
}

pub(crate) fn emit(signal: Signal) {
    if let Some(app) = instance() {
        app.emit_by_name::<()>(signal.name(), &[]);
    }
}

pub(crate) fn unread_total() -> u32 {
    instance().map_or(0, |app| app.imp().unread_total.get())
}

pub(crate) fn publish_unread_total(total: u32) {
    let Some(app) = instance() else {
        return;
    };
    if app.imp().unread_total.replace(total) != total {
        emit(Signal::Unread);
        crate::shell::launcher::show(total);
        crate::shell::tray::show(total);
    }
}

pub(crate) fn listen(owner: &impl IsA<gtk::Widget>, signal: Signal, callback: impl Fn() + 'static) {
    listen_to(owner, signal.name(), move |_| callback());
}

fn listen_to(
    owner: &impl IsA<gtk::Widget>,
    name: &'static str,
    callback: impl Fn(&[glib::Value]) + 'static,
) {
    let Some(app) = instance() else {
        return;
    };
    let id = app.connect_local(name, false, move |values| {
        callback(values);
        None
    });
    crate::support::widgets::on_destroy(owner, move || {
        if let Some(app) = instance() {
            app.disconnect(id);
        }
    });
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;

    #[test]
    fn listener_stops_after_widget_drop() {
        skip_without_gtk!();
        let app = crate::test_support::breve_app();
        app.set_default();
        let owner = gtk::Label::new(None);
        let heard = Rc::new(Cell::new(0));
        let counter = heard.clone();
        listen(&owner, Signal::Contacts, move || {
            counter.set(counter.get() + 1);
        });

        emit(Signal::Contacts);
        emit(Signal::Profile);
        assert_eq!(heard.get(), 1);

        drop(owner);
        emit(Signal::Contacts);
        assert_eq!(heard.get(), 1);
    }

    #[test]
    fn every_signal_name_is_distinct() {
        let names: std::collections::HashSet<_> =
            Signal::ALL.iter().map(|signal| signal.name()).collect();
        assert_eq!(names.len(), Signal::ALL.len());
    }
}
