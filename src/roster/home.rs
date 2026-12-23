use super::*;
use crate::support::widgets::SetClass;

impl RosterView {
    pub(super) fn connect_home_launcher(&self) {
        let imp = self.imp();

        imp.home_button
            .connect_clicked(weak!(self as this, move |_| {
                if let Some(window) = this.window() {
                    window.select_home();
                }
            }));

        self.apply_home_visibility(crate::settings::layout_toggles());

        crate::support::widgets::settings_listener_for(
            self,
            "roster-layout",
            crate::settings::LAYOUT_KEYS,
            weak!(self as this, move |keys| {
                // A preset writes twelve keys at once, and three of them reach this listener.
                let updates = crate::settings::roster_updates(keys);
                if updates.home_visibility {
                    this.apply_home_visibility(crate::settings::layout_toggles());
                }
                if updates.chat_nav {
                    this.imp().refresh_chat_nav_class();
                }
                if updates.layout {
                    this.apply_layout_if_changed();
                }
            }),
        );
    }

    pub(crate) fn setup_home_view(&self, home: &crate::home::HomeView) {
        let imp = self.imp();
        if let Some(roster) = imp.roster.get() {
            home.set_roster(roster);
        }
        // The child sets resolve asynchronously, so Home reads the cache on each pass. A snapshot
        // goes stale.
        home.set_space_children_source(glib::clone!(
            #[weak(rename_to = this)]
            self,
            #[upgrade_or_default]
            move || {
                let children = this.imp().space.children.borrow();
                children.clone()
            }
        ));

        home.set_client_source(glib::clone!(
            #[weak(rename_to = this)]
            self,
            #[upgrade_or_default]
            move || this.imp().client.borrow().clone()
        ));

        home.connect_show_all_unread(weak!(self as this, move || this
            .imp()
            .unread_button
            .set_active(true)));
        home.connect_room_activated(weak!(self as this, move |room| {
            if let Some(cb) = this.imp().on_room_activated.borrow().as_ref() {
                cb(room);
            };
        }));
    }

    pub(super) fn leave_home(&self) {
        if let Some(window) = self.window() {
            window.leave_home();
        }
    }

    pub(super) fn refresh_home(&self) {
        if let Some(home) = self.built_home() {
            home.refresh();
        }
    }

    pub(crate) fn built_home(&self) -> Option<crate::home::HomeView> {
        self.window().and_then(|window| window.built_home())
    }

    fn apply_layout_if_changed(&self) {
        let imp = self.imp();
        let layout = crate::settings::ROSTER_LAYOUT.get();
        if imp.applied_layout.get() == layout {
            return;
        }
        imp.applied_layout.set(layout);
        if let Some(roster) = imp.roster.get() {
            imp.apply_roster_layout(layout, roster);
        }
    }

    fn apply_home_visibility(&self, toggles: crate::domain::layout::Toggles) {
        self.imp().home_button.set_visible(toggles.home_surface);
        let Some(window) = self.window() else {
            return;
        };
        if !toggles.home_surface {
            window.retire_home();
        } else if !window.has_docked_tabs() {
            window.select_home();
        } else {
            window.ensure_home();
        }
    }

    pub(super) fn showing_home(&self) -> bool {
        self.window().is_some_and(|window| window.showing_home())
    }

    pub(super) fn window(&self) -> Option<crate::window::MatrixClientWindow> {
        self.root()
            .and_downcast::<gtk::Window>()
            .and_downcast::<crate::window::MatrixClientWindow>()
    }

    pub(crate) fn set_home_selected(&self, selected: bool) {
        let button = self.imp().home_button.get();
        button.set_class("selected", selected);
    }
}
