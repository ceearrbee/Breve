use adw::subclass::prelude::*;
use gettextrs::gettext;
use gtk::gio;
use gtk::prelude::*;

use crate::roster::RosterView;
use crate::shell::login::LoginView;

/// Buddy list (340) plus 480 for the chat, in sp.
pub(crate) const NARROW_WIDTH: i32 = 820;

mod imp {
    use std::cell::RefCell;

    use super::*;

    #[derive(Debug, Default, gtk::CompositeTemplate)]
    #[template(resource = "/io/github/ceearrbee/Breve/window.ui")]
    pub struct MatrixClientWindow {
        #[template_child]
        pub onboarding_overlay: TemplateChild<gtk::Overlay>,
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub main_menu_button: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub loading_menu_button: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub restore_menu_button: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub login_menu_button: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub login_view: TemplateChild<LoginView>,
        #[template_child]
        pub restore_failed_page: TemplateChild<adw::StatusPage>,
        #[template_child]
        pub restore_keyring_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub loading_page: TemplateChild<adw::StatusPage>,
        #[template_child]
        pub loading_slow: TemplateChild<gtk::Box>,
        #[template_child]
        pub loading_slow_label: TemplateChild<gtk::Label>,
        pub(super) slow_watch: crate::support::generation::Generation,
        #[template_child]
        pub roster_view: TemplateChild<RosterView>,
        #[template_child]
        pub session_split: TemplateChild<gtk::Paned>,
        #[template_child]
        pub session_toasts: TemplateChild<adw::ToastOverlay>,
        #[template_child]
        pub session_toolbar: TemplateChild<adw::ToolbarView>,
        #[template_child]
        pub session_header: TemplateChild<adw::HeaderBar>,
        pub(crate) connection_chip: std::cell::RefCell<Option<gtk::Box>>,
        #[template_child]
        pub show_roster_button: TemplateChild<gtk::Button>,
        pub(crate) panes: RefCell<Option<std::rc::Rc<super::split::Panes>>>,
        pub(crate) pane_plan: RefCell<Option<super::panes::Layout>>,
        pub(crate) drop_intent:
            std::cell::Cell<Option<(super::panes::PaneId, Option<super::panes::Side>)>>,
        pub(crate) home: RefCell<Option<crate::home::HomeView>>,
        pub(crate) space_page: RefCell<Option<crate::roster::space_view::SpaceView>>,
        pub(crate) closing_session: std::cell::Cell<bool>,
        pub(crate) snapping: std::cell::Cell<bool>,
        pub close_keys: RefCell<Option<gtk::EventControllerKey>>,
        pub narrow: std::cell::Cell<bool>,
        pub(crate) pending_roster_width: std::cell::Cell<i32>,
        pub(crate) drag_landing: std::cell::Cell<Option<i32>>,
        pub(crate) pointer_down: std::cell::Cell<bool>,
        pub(crate) split_collapse_wired: std::cell::Cell<bool>,
        pub(crate) collapse_animation: std::cell::RefCell<Option<adw::TimedAnimation>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MatrixClientWindow {
        const NAME: &'static str = "MatrixClientWindow";
        type Type = super::MatrixClientWindow;
        type ParentType = adw::ApplicationWindow;

        fn class_init(klass: &mut Self::Class) {
            LoginView::ensure_type();
            RosterView::ensure_type();
            klass.bind_template();
            klass.install_action("win.toggle-sidebar", None, |window, _, _| {
                window.roster_view().toggle_list_collapse();
            });
            klass.install_action("win.show-home", None, |window, _, _| {
                let home_layout = crate::settings::layout_toggles().home_surface;
                match super::home_page::home_missing_notice(home_layout) {
                    Some(notice) => window.imp().session_toasts.add_toast(notice),
                    None => window.select_home(),
                }
            });
            klass.install_action("win.focus-composer", None, |window, _, _| {
                if let Some(tab) = window.selected_tab() {
                    tab.focus_composer_when_ready();
                }
            });
            klass.install_action("win.next-region", None, |window, _, _| {
                if !crate::onboarding::card::enter_on(window.upcast_ref()) {
                    crate::support::regions::cycle(window.upcast_ref(), false);
                }
            });
            klass.install_action("win.previous-region", None, |window, _, _| {
                crate::support::regions::cycle(window.upcast_ref(), true);
            });
            klass.install_action("win.split-right", None, |window, _, _| {
                window.split_active(super::panes::Side::Right);
            });
            klass.install_action("win.split-below", None, |window, _, _| {
                window.split_active(super::panes::Side::Down);
            });
            klass.install_action("win.close-pane", None, |window, _, _| {
                if let Some(parts) = window.active_pane() {
                    window.close_pane(parts.id);
                }
            });
            klass.install_action("win.next-pane", None, |window, _, _| {
                window.cycle_pane(false);
            });
            klass.install_action("win.previous-pane", None, |window, _, _| {
                window.cycle_pane(true);
            });
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for MatrixClientWindow {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_title(Some(&crate::profile::shown_name()));
            crate::appearance::install_app_zoom(&*self.obj());
            self.obj().install_narrow_breakpoint();
            self.obj().close_late_dialogs();
            self.obj().sync_primary_menu();
            self.obj().route_switch_keys();
            self.obj().offer_the_icon_dock();
            self.obj().follow_sides();
            update_menu::follow_updates(&self.main_menu_button);
            let chip = crate::shell::connection::chip();
            self.session_header.pack_end(&chip);
            self.connection_chip.replace(Some(chip));
        }

        fn dispose(&self) {
            if let Some(animation) = self.collapse_animation.take() {
                adw::prelude::AnimationExt::pause(&animation);
            }
            self.pane_plan.replace(None);
            drop(self.panes.take());
            drop(self.home.take());
            drop(self.space_page.take());
        }
    }
    impl WidgetImpl for MatrixClientWindow {}
    impl WindowImpl for MatrixClientWindow {}
    impl ApplicationWindowImpl for MatrixClientWindow {}
    impl AdwApplicationWindowImpl for MatrixClientWindow {}
}

mod chrome;
mod collapse;
mod dock;
mod home_page;
pub(crate) mod panes;
mod sides;
mod slow_start;
mod space_page;
mod split;
mod update_menu;
#[cfg(test)]
pub(crate) use update_menu::show_update_on;
pub(crate) use update_menu::{follow_updates, main_menu_seen, main_menu_toured};

glib::wrapper! {
    pub struct MatrixClientWindow(ObjectSubclass<imp::MatrixClientWindow>)
        @extends gtk::Widget, gtk::Window, gtk::ApplicationWindow, adw::ApplicationWindow,
        @implements gio::ActionGroup, gio::ActionMap, gtk::Accessible, gtk::Buildable,
            gtk::ConstraintTarget, gtk::Native, gtk::Root, gtk::ShortcutManager;
}

impl MatrixClientWindow {
    pub fn new(app: &impl IsA<gtk::Application>) -> Self {
        let window: Self = glib::Object::builder().property("application", app).build();
        crate::settings::bind_window_state(&window);
        window
    }

    pub(crate) fn existing_tab_view(&self) -> Option<adw::TabView> {
        self.active_pane().map(|parts| parts.view.clone())
    }

    fn refresh_strip(&self) {
        let navigation = crate::settings::CHAT_NAVIGATION.get();
        for parts in self.all_panes() {
            let rooms = crate::chat_window::tab_count_in(&parts.view);
            parts
                .bar
                .set_visible(bar_visible(navigation, rooms, parts.covers_tabs()));
        }
    }

    fn route_switch_keys(&self) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = window)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, keyval, _, state| {
                let Some(forward) = switch_key(keyval, state) else {
                    return glib::Propagation::Proceed;
                };
                if adw::prelude::AdwApplicationWindowExt::visible_dialog(&window).is_some() {
                    return glib::Propagation::Proceed;
                }
                let strip = strip_names_rooms(crate::settings::CHAT_NAVIGATION.get());
                let tabs = window.active_pane().map_or(0, |parts| {
                    u32::try_from(crate::chat_window::tab_count_in(&parts.view)).unwrap_or(u32::MAX)
                });
                if tab_key_target(strip, tabs, window.covering_tabs()) == TabKeys::Tabs {
                    return glib::Propagation::Proceed;
                }
                window.roster_view().cycle_conversation(forward);
                glib::Propagation::Stop
            }
        ));
        self.add_controller(keys);
    }

    pub(crate) fn embedded_chat(&self) -> Option<crate::chat::ChatView> {
        if self.covering_tabs() {
            return None;
        }
        self.existing_tab_view()
            .as_ref()
            .and_then(crate::chat_window::chat_view_in)
    }

    pub(crate) fn onboarding_overlay(&self) -> gtk::Overlay {
        self.imp().onboarding_overlay.get()
    }

    pub(crate) fn main_menu_button(&self) -> gtk::MenuButton {
        self.imp().main_menu_button.get()
    }

    pub fn login_view(&self) -> LoginView {
        self.imp().login_view.get()
    }

    pub fn roster_view(&self) -> RosterView {
        self.imp().roster_view.get()
    }

    pub(crate) fn toast(&self, message: &str) {
        self.imp()
            .session_toasts
            .add_toast(crate::support::widgets::plain_toast(message));
    }

    pub fn show_loading(&self) {
        let imp = self.imp();
        imp.loading_page.set_title(&gettext("Breve"));
        imp.loading_page
            .set_description(Some(&gettext("Starting…")));
        imp.stack.set_visible_child_name("loading");
        self.watch_slow_start();
    }

    pub(crate) fn show_opening_session(&self) {
        let imp = self.imp();
        imp.loading_page.set_title(&gettext("Opening Your Session"));
        imp.loading_page
            .set_description(Some(&gettext("Loading messages stored on this device.")));
        imp.stack.set_visible_child_name("loading");
    }

    pub fn show_login(&self) {
        self.imp().login_view.clear_password();
        self.imp().stack.set_visible_child_name("login");
    }

    pub(crate) fn show_restore_failed(&self, reason: &str, keyring: bool) {
        let imp = self.imp();
        imp.restore_failed_page.set_description(Some(reason));
        imp.restore_keyring_button.set_visible(keyring);
        imp.stack.set_visible_child_name("restore-failed");
    }

    // The parent password prompt stays, as One More Hour opens it there. So does a recovery key
    // nobody saved yet.
    pub(crate) fn close_dialogs(&self) {
        let open: Vec<adw::Dialog> = adw::prelude::AdwApplicationWindowExt::dialogs(self)
            .iter::<adw::Dialog>()
            .flatten()
            .collect();
        for dialog in open {
            if adw::prelude::AdwDialogExt::can_close(&dialog)
                && dialog.widget_name() != crate::support::parent_prompt::PROMPT_NAME
            {
                adw::prelude::AdwDialogExt::force_close(&dialog);
            }
        }
    }

    // A shortcut works on the resting page, so a dialog it opens closes again.
    fn close_late_dialogs(&self) {
        adw::prelude::AdwApplicationWindowExt::connect_visible_dialog_notify(self, |window| {
            if window.imp().stack.visible_child_name().as_deref() == Some("resting") {
                glib::idle_add_local_once(weak!(window, move || window.close_dialogs()));
            }
        });
    }

    pub(crate) fn set_resting(&self, opens_at: Option<u8>) {
        let stack = &self.imp().stack;
        let shown = stack.visible_child_name();
        // The sign-in page never rests, so its dialogs stay.
        if opens_at.is_some() && matches!(shown.as_deref(), Some("session" | "resting")) {
            self.close_dialogs();
        }
        let hour = opens_at.map(|hour| hour.to_string());
        let current = stack
            .child_by_name("resting")
            .map(|page| page.widget_name().to_string());
        if hour.is_some() && current == hour && shown.as_deref() == Some("resting") {
            return;
        }
        if let Some(old) = stack.child_by_name("resting") {
            stack.remove(&old);
        }
        match opens_at {
            Some(hour) if matches!(shown.as_deref(), Some("session" | "resting")) => {
                let page = adw::ToolbarView::new();
                page.add_top_bar(&adw::HeaderBar::new());
                page.set_content(Some(&crate::preferences::parental_rows::resting_page(hour)));
                page.set_widget_name(&hour.to_string());
                stack.add_named(&page, Some("resting"));
                stack.set_visible_child_name("resting");
            }
            _ if shown.as_deref() == Some("resting") => stack.set_visible_child_name("session"),
            _ => {}
        }
    }

    /// `reopening` counts the conversations to replay, one per main-loop turn, so none is open yet.
    pub fn show_session(&self, reopening: usize) {
        self.imp().stack.set_visible_child_name("session");
        self.set_resting(crate::support::parent_lock::resting_until());
        if !crate::settings::layout_toggles().home_surface {
            return;
        }
        let view = self.ensure_tab_view();
        let rooms = reopening.max(self.open_room_ids().len());
        match initial_page(crate::settings::layout_toggles().land_on_home, rooms) {
            InitialPage::Home => self.select_home(),
            InitialPage::LastRoom => {
                if view.n_pages() > 0 {
                    crate::support::generation::select_for_open(|| {
                        view.set_selected_page(&view.nth_page(view.n_pages() - 1));
                    });
                }
            }
        }
    }

    pub(crate) fn open_room_embedded(
        &self,
        room: &crate::models::RoomObject,
        raise: crate::chat_window::Raise,
    ) {
        if crate::chat_window::raise_held(&self.app_windows(), &room.room_id(), None, raise) {
            return;
        }
        let Some(parts) = self.pane_for_entry(&room.room_id()) else {
            return;
        };
        crate::chat_window::add_or_focus_in(&parts.view, room, raise);
        self.after_docked_open(parts.id, raise);
    }

    pub(crate) fn open_thread_embedded(
        &self,
        room: &crate::models::RoomObject,
        root_id: matrix_sdk::ruma::OwnedEventId,
        raise: crate::chat_window::Raise,
    ) {
        let held_room = room.room_id();
        if crate::chat_window::raise_held(
            &self.app_windows(),
            &held_room,
            Some(root_id.as_str()),
            raise,
        ) {
            return;
        }
        let entry = crate::application::encode_tab(&held_room, Some(root_id.as_str()), 0);
        let Some(parts) = self.pane_for_entry(&entry) else {
            return;
        };
        crate::chat_window::open_thread_in(&parts.view, room, root_id, raise);
        self.after_docked_open(parts.id, raise);
    }

    pub(crate) fn add_view_embedded(
        &self,
        room: &crate::models::RoomObject,
        thread: Option<matrix_sdk::ruma::OwnedEventId>,
        number: u32,
        raise: crate::chat_window::Raise,
    ) {
        let entry = crate::application::encode_tab(
            &room.room_id(),
            thread.as_deref().map(matrix_sdk::ruma::EventId::as_str),
            number,
        );
        let Some(parts) = self.pane_for_entry(&entry) else {
            return;
        };
        crate::chat_window::add_view_in(&parts.view, room, thread, number, raise);
        self.after_docked_open(parts.id, raise);
    }

    pub(crate) fn raise_docked(&self, tab: &crate::room_tab::RoomTab) {
        let Some(parts) = self
            .all_panes()
            .into_iter()
            .find(|parts| crate::chat_window::select_tab_in(&parts.view, tab))
        else {
            return;
        };
        self.after_docked_open(parts.id, crate::chat_window::Raise::Now);
    }

    fn after_docked_open(&self, id: panes::PaneId, raise: crate::chat_window::Raise) {
        if raise == crate::chat_window::Raise::Now {
            self.focus_pane(id);
            self.show_tabs();
        }
    }

    fn app_windows(&self) -> Vec<gtk::Window> {
        self.application()
            .map(|app| app.windows())
            .unwrap_or_default()
    }

    pub(crate) fn has_docked_tabs(&self) -> bool {
        self.tab_views()
            .iter()
            .any(|view| crate::chat_window::tab_count_in(view) > 0)
    }

    pub fn open_room_ids(&self) -> Vec<String> {
        self.tab_views()
            .iter()
            .flat_map(crate::chat_window::open_room_ids_in)
            .collect()
    }

    pub fn open_record_entries(&self) -> Vec<String> {
        self.tab_views()
            .iter()
            .flat_map(crate::chat_window::open_record_entries_in)
            .collect()
    }

    pub fn retry_decryption(&self) {
        for view in self.tab_views() {
            crate::chat_window::retry_decryption_in(&view);
        }
    }

    pub fn retry_media(&self) {
        for view in self.tab_views() {
            crate::chat_window::retry_media_in(&view);
        }
    }

    pub fn selected_room_id(&self) -> Option<String> {
        self.selected_tab()
            .map(|tab| tab.room_id())
            .filter(|id| !id.is_empty())
    }

    pub(crate) fn selected_tab(&self) -> Option<crate::room_tab::RoomTab> {
        if self.covering_tabs() {
            return None;
        }
        self.existing_tab_view()
            .as_ref()
            .and_then(adw::TabView::selected_page)
            .and_then(|page| page.child().downcast::<crate::room_tab::RoomTab>().ok())
    }

    pub fn collapse_embedded_panel(&self) {
        let imp = self.imp();
        if imp.panes.borrow().is_none() || imp.home.borrow().is_some() {
            return;
        }
        self.undock_pane();
        // A window with no buddy list and no conversation would be empty, so the stage past the
        // icon strip is removed.
        imp.roster_view.offer_list_collapse();
        if imp.roster_view.collapse() == crate::domain::layout::Collapse::Away {
            imp.roster_view
                .set_collapse_transient(crate::domain::layout::collapse_of_settings(
                    crate::settings::SIDEBAR_COLLAPSED.get(),
                    false,
                ));
        }
        self.drop_panes();
        if let Some(controller) = imp.close_keys.take() {
            self.remove_controller(&controller);
        }
        self.refresh_pane_actions();
    }

    pub(crate) fn ensure_tab_view(&self) -> adw::TabView {
        self.ensure_panes();
        match self.active_pane() {
            Some(parts) => parts.view.clone(),
            None => adw::TabView::new(),
        }
    }
}

fn bar_visible(
    chat_navigation: crate::settings::ChatNavigation,
    room_pages: usize,
    home_showing: bool,
) -> bool {
    strip_names_rooms(chat_navigation) && room_pages > 0 && !home_showing
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PaneAction {
    Stay,
    ShowHome,
    Collapse,
}

pub(crate) fn pane_action(home_page: bool, room_pages: usize) -> PaneAction {
    if room_pages > 0 {
        PaneAction::Stay
    } else if home_page {
        PaneAction::ShowHome
    } else {
        PaneAction::Collapse
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TabKeys {
    Tabs,
    BuddyList,
}

pub(crate) fn tab_key_target(strip: bool, tabs: u32, home: bool) -> TabKeys {
    if strip && tabs >= 2 && !home {
        TabKeys::Tabs
    } else {
        TabKeys::BuddyList
    }
}

/// `None` includes Ctrl+Shift+Page Up and Down, which move a tab.
pub(crate) fn switch_key(keyval: gtk::gdk::Key, state: gtk::gdk::ModifierType) -> Option<bool> {
    use gtk::gdk::{Key, ModifierType as M};
    let mods =
        state & (M::CONTROL_MASK | M::SHIFT_MASK | M::ALT_MASK | M::SUPER_MASK | M::META_MASK);
    let shift = mods == M::CONTROL_MASK | M::SHIFT_MASK;
    if mods != M::CONTROL_MASK && !shift {
        return None;
    }
    match keyval {
        Key::Tab | Key::ISO_Left_Tab | Key::KP_Tab => Some(!shift),
        Key::Page_Down | Key::KP_Page_Down if !shift => Some(true),
        Key::Page_Up | Key::KP_Page_Up if !shift => Some(false),
        _ => None,
    }
}

pub(crate) fn pane_shortcuts(active: bool, strip: bool) -> adw::TabViewShortcuts {
    if active && strip {
        adw::TabViewShortcuts::ALL_SHORTCUTS
    } else {
        adw::TabViewShortcuts::NONE
    }
}

pub(crate) fn strip_names_rooms(chat_navigation: crate::settings::ChatNavigation) -> bool {
    chat_navigation != crate::settings::ChatNavigation::Roster
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InitialPage {
    Home,
    LastRoom,
}

pub(crate) fn initial_page(land_on_home: bool, reopened_rooms: usize) -> InitialPage {
    if land_on_home || reopened_rooms == 0 {
        InitialPage::Home
    } else {
        InitialPage::LastRoom
    }
}

#[cfg(test)]
mod badge_probe;
#[cfg(test)]
mod hover_bar_probe;
#[cfg(test)]
mod layout_pictures;
#[cfg(test)]
mod redesign_pictures;
#[cfg(test)]
mod right_click_probe;
#[cfg(test)]
pub(crate) mod screenshots;
#[cfg(test)]
mod site_pictures;
#[cfg(test)]
mod tab_grid_probe;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tour_picture;
#[cfg(test)]
mod video;

#[cfg(test)]
mod tab_key_tests {
    use super::{pane_shortcuts, switch_key, tab_key_target, TabKeys};
    use adw::TabViewShortcuts as S;
    use gtk::gdk::{Key, ModifierType as M};

    #[test]
    fn switch_keys_name_their_direction() {
        let ctrl = M::CONTROL_MASK;
        assert_eq!(switch_key(Key::Tab, ctrl), Some(true));
        assert_eq!(
            switch_key(Key::ISO_Left_Tab, ctrl | M::SHIFT_MASK),
            Some(false)
        );
        assert_eq!(switch_key(Key::Tab, ctrl | M::SHIFT_MASK), Some(false));
        assert_eq!(switch_key(Key::Page_Down, ctrl), Some(true));
        assert_eq!(switch_key(Key::Page_Up, ctrl), Some(false));
        assert_eq!(switch_key(Key::Tab, M::empty()), None);
        assert_eq!(switch_key(Key::Page_Down, ctrl | M::ALT_MASK), None);
        assert_eq!(switch_key(Key::Page_Down, ctrl | M::SHIFT_MASK), None);
    }

    #[test]
    fn stripless_pane_no_tab_keys() {
        assert_eq!(pane_shortcuts(false, true), S::NONE);
        assert_eq!(pane_shortcuts(true, true), S::ALL_SHORTCUTS);
        assert_eq!(pane_shortcuts(true, false), S::NONE);
    }

    #[test]
    fn ctrl_tab_follows_what_shows() {
        // (strip shows, tabs, Home shows)
        assert_eq!(tab_key_target(true, 2, false), TabKeys::Tabs);
        assert_eq!(tab_key_target(true, 5, false), TabKeys::Tabs);
        for (strip, tabs, home) in [
            (true, 1, false),
            (true, 0, false),
            (true, 3, true),
            (false, 3, false),
            (false, 0, true),
        ] {
            assert_eq!(
                tab_key_target(strip, tabs, home),
                TabKeys::BuddyList,
                "{strip} {tabs} {home}"
            );
        }
    }
}
