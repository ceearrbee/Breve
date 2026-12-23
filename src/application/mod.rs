use gettextrs::gettext;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::gio;
use matrix_sdk::ruma::{OwnedRoomId, RoomId};
use matrix_sdk::Client;
use matrix_sdk_ui::sync_service::SyncService;

use crate::chat_window::ChatWindow;
use crate::models::RoomObject;
use crate::window::MatrixClientWindow;

pub(crate) mod accels;

const QUIT_DRAIN: std::time::Duration = std::time::Duration::from_secs(2);

mod actions;
mod attach;
mod crash;
mod expiry;
mod focus;
mod invite;
mod lifecycle;
mod link_profile;
mod logout;
mod notify;
mod open;
mod parental_rules;
mod performance;
pub(crate) mod platform_notice;
mod present;
mod reopen;
mod resting;
mod restore;
mod switcher;
mod sync;
pub(crate) use open::found as open_found;
pub(crate) use reopen::{decode_entry, encode_tab};
mod route;
mod signals;
mod subscriptions;
mod teardown;
pub(crate) use route::{join_room_or_alias, open_matrix_uri, route_label_links};
mod updates;
mod walks;

use present::{present_about, present_incoming_verification, present_preferences};
pub(crate) use signals::*;
pub(crate) use updates::{latest_release, UpdateOutcome};

const ROOM_TYPE_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct MatrixClientApplication {
        pub session: RefCell<Option<Client>>,
        pub sync_service: RefCell<Option<Arc<SyncService>>>,
        pub(crate) room_feed: RefCell<Option<crate::matrix::RoomFeed>>,
        pub(crate) sync_starting: std::cell::Cell<bool>,
        pub(crate) expired_unseen: RefCell<Option<(Option<String>, Option<String>)>>,
        pub(crate) waiting_verifications: RefCell<Vec<super::attach::Waiting>>,
        pub(crate) verification_gate:
            std::rc::Rc<RefCell<crate::domain::verification_gate::VerificationGate>>,
        pub(crate) window_sources: RefCell<Vec<(glib::WeakRef<MatrixClientWindow>, glib::Source)>>,
        pub(crate) shown_connection: std::cell::Cell<Option<crate::matrix::connection::Connection>>,
        /// Their senders live in the session client, so only an abort ends these futures.
        pub session_futures: RefCell<Vec<glib::JoinHandle<()>>>,
        /// Stops a later activation from adding a second set of listeners.
        pub settings_watched: std::cell::Cell<bool>,
        /// Keyed by tab-grouping bucket (`""` for the one shared window).
        pub chat_windows: RefCell<std::collections::HashMap<String, ChatWindow>>,
        pub subscribed_rooms: RefCell<HashSet<OwnedRoomId>>,
        pub(crate) subscription_sweep: std::cell::OnceCell<Box<dyn Fn()>>,
        pub notifications_enabled: Arc<AtomicBool>,
        pub notification_show_content: Arc<AtomicBool>,
        pub call_notices: Arc<AtomicBool>,
        pub background_guard: RefCell<Option<gio::ApplicationHoldGuard>>,
        pub quitting: std::cell::Cell<bool>,
        pub replaying: std::cell::Cell<bool>,
        /// A teardown or a newer replay increments it, so an old chain's end can't start a
        /// recording.
        pub(crate) replay: crate::support::generation::Generation,
        pub(crate) mentions: crate::models::MentionLog,
        pub(crate) recents: RefCell<crate::navigation::MruList>,
        pub(crate) closed_rooms: RefCell<Vec<super::reopen::ClosedTab>>,
        pub(crate) latest_release: RefCell<Option<crate::shell::updates::Release>>,
        pub(crate) unread_total: std::cell::Cell<u32>,
    }

    impl std::fmt::Debug for MatrixClientApplication {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("MatrixClientApplication")
                .finish_non_exhaustive()
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MatrixClientApplication {
        const NAME: &'static str = "MatrixClientApplication";
        type Type = super::MatrixClientApplication;
        type ParentType = adw::Application;
    }

    impl ObjectImpl for MatrixClientApplication {
        fn signals() -> &'static [glib::subclass::Signal] {
            static SIGNALS: std::sync::OnceLock<Vec<glib::subclass::Signal>> =
                std::sync::OnceLock::new();
            SIGNALS.get_or_init(|| {
                super::Signal::ALL
                    .iter()
                    .map(|signal| glib::subclass::Signal::builder(signal.name()).build())
                    .collect()
            })
        }
    }

    impl ApplicationImpl for MatrixClientApplication {
        // See `crate::logging::crash`: a run that ends here ended cleanly.
        fn shutdown(&self) {
            // Stop the sound before the drain, so its queued pause runs during it.
            crate::shell::sound::release_at_quit();
            // The main loop has stopped, so run timer-delayed saves now and give work from a close
            // or edit time to finish.
            crate::support::debounce::flush_kept();
            let left =
                crate::support::quit::drain(&glib::MainContext::default(), super::QUIT_DRAIN);
            if left > 0 {
                tracing::warn!(left, "work did not finish before quit");
            }
            // A close during the drain can start a save on a timer.
            crate::support::debounce::flush_kept();
            crate::chat::flush_drafts_at_quit();
            crate::support::paths::sweep_decrypted_at_quit();
            crate::shell::launcher::show_final();
            // Unrealize a thread-local renderer now, before exit handlers run after GDK shuts down.
            crate::chat_window::release_tab_renderer();
            self.parent_shutdown();
            // Clear the crash mark last, so a panic anywhere in the shutdown still marks the run.
            crate::logging::crash::clear();
        }

        fn startup(&self) {
            self.parent_startup();
            // Set before any client exists, so every request uses the same proxy settings.
            crate::support::net::set_choice(crate::support::net::ProxyChoice::stored(
                &crate::settings::PROXY_MODE.get(),
                &crate::settings::PROXY_URL.get(),
            ));
            self.obj().setup_profiles_action();
            self.obj().watch_the_network();
            #[cfg(unix)]
            self.obj().quit_on_signals();
            crate::settings::connect_changed("identity", crate::settings::IDENTITY_KEYS, |_| {
                crate::identity::index::invalidate();
            });
            let last_run = crate::settings::LAST_RUN_VERSION.get();
            if crate::shell::updates::crosses_store_rebuild(&last_run, crate::config::VERSION) {
                crate::settings::STORE_REBUILT_NOTICE.set(true);
            }
            if last_run != crate::config::VERSION {
                crate::settings::LAST_RUN_VERSION.set(crate::config::VERSION);
            }
            // libspelling must be initialized once before any spellcheck adapter.
            spelling::init();
            crate::support::fonts::register_bundled();
            #[cfg(feature = "string-pick")]
            crate::support::string_pick::install();
            #[cfg(feature = "string-pick")]
            crate::support::surfaces::install();
            crate::support::runtime::spawn_detached(async {
                crate::logging::warn_err(
                    "failed to read GIF key from keyring",
                    crate::gif::key::load().await,
                );
            });
            crate::support::paths::sweep_decrypted();
            crate::chat::prune_kept_voice();
            crate::chat::warm_media();
            crate::models::set_image_box_source(|| {
                let metrics = crate::appearance::metrics();
                (
                    u32::try_from(metrics.image_max_w).unwrap_or(0),
                    u32::try_from(metrics.image_max_h).unwrap_or(0),
                )
            });
            crate::application::apply_color_scheme(crate::settings::COLOR_SCHEME.get());
            let provider = gtk::CssProvider::new();
            provider.load_from_string(&crate::appearance::base_css());
            if let Some(display) = gtk::gdk::Display::default() {
                gtk::style_context_add_provider_for_display(
                    &display,
                    &provider,
                    gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
                );
                // Some host icon themes lack some Adwaita icons.
                gtk::IconTheme::for_display(&display)
                    .add_resource_path("/io/github/ceearrbee/Breve/icons");
            }
            performance::start();
            self.obj().watch_performance_mode();
            crate::appearance::apply();
            crate::appearance::watch_reduced_motion();
            crate::appearance::apply_room_looks();
            crate::appearance::watch_color_scheme();
            crate::appearance::watch_high_contrast();
            self.obj().setup_shortcuts();
            self.obj().setup_tray();
            if crate::shell::updates::applies_here() {
                self.obj().start_update_checks();
            }
            crate::support::metrics::start();
            self.obj().follow_window_focus();
            crate::shell::popup_guard::install(&*self.obj());
        }

        // `GApplication` calls this instead of `activate`. A `matrix:` link has no file, so read
        // the URI.
        fn open(&self, files: &[gio::File], _hint: &str) {
            let app = self.obj();
            let routes: Vec<_> = files
                .iter()
                .map(|file| app.link_route(&file.uri()))
                .collect();
            if routes
                .iter()
                .any(|(_, to)| super::link_profile::needs_window(to))
            {
                self.activate();
            }
            for (uri, to) in routes {
                app.follow_link(&uri, to);
            }
        }

        fn activate(&self) {
            let app = self.obj();
            let existing = app.roster_window();
            let live = self.session.borrow().clone();
            let step = super::activation(existing.is_some(), live.is_some());
            let fresh = existing.is_none();
            let window = existing.unwrap_or_else(|| MatrixClientWindow::new(&*app));
            if fresh {
                app.probe_renderer(&window);
            }
            window.present();
            if fresh && !super::crash::notice_crash(&window) {
                super::platform_notice::notice_once(&window);
            }
            crate::support::platform::follow_system_settings(&window);
            // A second launch calls `activate` on the running instance and only shows the window.
            if step == super::Activation::Present {
                return;
            }
            app.setup_login(&window);
            app.setup_restore_actions(&window);
            app.setup_confirm_logout_action(&window);
            app.setup_window_actions(&window);
            app.setup_window_lifecycle(&window);
            app.setup_open_new_room();
            app.setup_reconnect_action();
            app.setup_show_around_action(&window);
            app.watch_allowed_hours();
            // Replaces a login entry of 0.2.0, which opens Main, or one with an old program path.
            if app.watch_settings_once() && crate::settings::open_at_login() {
                crate::shell::background::renew();
            }
            match (step, live) {
                (super::Activation::Reattach, Some(client)) => {
                    app.reattach(&window, &client);
                }
                _ => {
                    if !app.explain_unseen_expiry(&window) {
                        app.restore_session(&window);
                    }
                }
            }
        }
    }

    impl GtkApplicationImpl for MatrixClientApplication {
        fn window_added(&self, window: &gtk::Window) {
            self.parent_window_added(window);
            crate::support::platform::fit_on_screen(window);
        }

        fn window_removed(&self, window: &gtk::Window) {
            self.parent_window_removed(window);
            if let Some(window) = window.downcast_ref::<MatrixClientWindow>() {
                self.obj().release_window(window);
            }
            self.obj().sweep_subscriptions_later();
        }
    }
    impl AdwApplicationImpl for MatrixClientApplication {}
}

glib::wrapper! {
    pub struct MatrixClientApplication(ObjectSubclass<imp::MatrixClientApplication>)
        @extends gio::Application, gtk::Application, adw::Application,
        @implements gio::ActionGroup, gio::ActionMap;
}

pub(crate) const NEW_PROFILE_ACTION: &str = "new-profile";
pub(crate) const RESTART_ACTION: &str = "restart";

impl MatrixClientApplication {
    pub fn new(application_id: &str, flags: gio::ApplicationFlags) -> Self {
        let app: Self = glib::Object::builder()
            .property("application-id", application_id)
            .property("resource-base-path", "/io/github/ceearrbee/Breve")
            .property("flags", flags)
            .build();
        app.add_profile_options();
        app
    }

    // `crate::profile::start` already read these, but `GOption` rejects the command line unless it
    // knows them.
    fn add_profile_options(&self) {
        let none = glib::Char::from(0u8);
        self.add_main_option(
            "profile",
            none,
            glib::OptionFlags::NONE,
            glib::OptionArg::String,
            &gettext("Open the existing profile NAME"),
            Some(&gettext("NAME")),
        );
        self.add_main_option(
            "new-profile",
            none,
            glib::OptionFlags::NONE,
            glib::OptionArg::String,
            &gettext("Create the profile NAME, then open it"),
            Some(&gettext("NAME")),
        );
        self.add_main_option(
            "isolated",
            none,
            glib::OptionFlags::NONE,
            glib::OptionArg::None,
            &gettext("Keep the new profile separate from all other profiles"),
            None,
        );
        self.add_main_option(
            "profile-picker",
            none,
            glib::OptionFlags::NONE,
            glib::OptionArg::None,
            &gettext("Show the profiles"),
            None,
        );
    }

    fn setup_profiles_action(&self) {
        let action = gio::SimpleAction::new(NEW_PROFILE_ACTION, None);
        action.connect_activate(weak!(self as app, move |_, _| {
            app.activate();
            glib::idle_add_local_once(glib::clone!(
                #[weak]
                app,
                move || {
                    // `--profile-picker` runs before the start reads the parent lock.
                    glib::spawn_future_local(async move {
                        crate::support::parent_lock::load().await;
                        let parent = app.active_window();
                        crate::dialogs::profiles::present(
                            parent.as_ref().map(gtk::prelude::Cast::upcast_ref),
                        );
                    });
                }
            ));
        }));
        self.add_action(&action);
    }

    pub(crate) fn mention_log(&self) -> crate::models::MentionLog {
        self.imp().mentions.clone()
    }

    fn setup_shortcuts(&self) {
        let quit = gio::SimpleAction::new("quit", None);
        quit.connect_activate(weak!(self as app, move |_, _| app.quit_app()));
        self.add_action(&quit);
        let restart = gio::SimpleAction::new(RESTART_ACTION, None);
        restart.connect_activate(weak!(self as app, move |_, _| app.quit_then(true)));
        self.add_action(&restart);
        self.setup_help_actions();

        accels::install(self.upcast_ref::<gtk::Application>());
    }

    fn setup_login(&self, window: &MatrixClientWindow) {
        window.login_view().connect_logged_in(glib::clone!(
            #[weak(rename_to = app)]
            self,
            #[weak]
            window,
            move |client| {
                tracing::info!(user = ?client.user_id().map(crate::logging::scoped), "logged in");
                app.start_session(&window, client);
            }
        ));
    }

    /// `active_window` is often a chat window.
    pub(crate) fn roster_window(&self) -> Option<MatrixClientWindow> {
        self.windows()
            .into_iter()
            .find_map(|window| window.downcast::<MatrixClientWindow>().ok())
    }

    pub(crate) fn retry_failed_media(&self) {
        crate::models::forget_all_media_failures();
        if let Some(window) = self.roster_window() {
            window.roster_view().reload_avatars();
        }
        for window in self.windows() {
            if let Some(chat) = window.downcast_ref::<ChatWindow>() {
                chat.retry_media();
            } else if let Some(roster) = window.downcast_ref::<MatrixClientWindow>() {
                roster.retry_media();
            }
        }
    }

    pub(crate) fn retry_open_decryption(&self) {
        for window in self.windows() {
            if let Some(chat) = window.downcast_ref::<ChatWindow>() {
                chat.retry_decryption();
            } else if let Some(roster) = window.downcast_ref::<MatrixClientWindow>() {
                roster.retry_decryption();
            }
        }
    }

    pub(crate) fn recompute_open_rooms(&self) {
        let ordered = self.open_rooms_ordered();
        let open: HashSet<String> = ordered
            .iter()
            .map(|entry| decode_entry(entry).room_id)
            .collect();
        let current = self
            .active_window()
            .and_then(|window| focus::selected_room_of(&window));
        if let Some(id) = &current {
            self.imp().recents.borrow_mut().record(id);
        }
        self.persist_open_rooms(&ordered, current.as_deref());
        let apart = self.rooms_open_apart();
        if let Some(window) = self.roster_window() {
            window
                .roster_view()
                .set_open_state(&open, &apart, current.as_deref());
        }
        self.sweep_subscriptions_later();
    }

    // A tab event only sees whether the window is active at that moment, so recompute on focus.
    fn follow_window_focus(&self) {
        self.connect_window_added(|app, window| {
            window.connect_is_active_notify(weak!(app, move |window| {
                if window.is_active() && is_room_window(window) {
                    // Idle, so GTK has moved the window to the front of the list.
                    glib::idle_add_local_once(glib::clone!(
                        #[weak]
                        app,
                        move || app.recompute_open_rooms()
                    ));
                }
            }));
        });
    }

    fn notification_flags(&self) -> [(Arc<AtomicBool>, crate::settings::Key<bool>); 9] {
        [
            (
                self.imp().notifications_enabled.clone(),
                crate::settings::NOTIFICATIONS_ENABLED,
            ),
            (
                self.imp().notification_show_content.clone(),
                crate::settings::NOTIFICATION_SHOW_CONTENT,
            ),
            (
                crate::matrix::notification_image::SHOW_IMAGES.clone(),
                crate::settings::NOTIFICATION_IMAGES,
            ),
            (
                crate::matrix::notification_layout::SHOW_ROOM.clone(),
                crate::settings::NOTIFICATION_ROOM_NAME,
            ),
            (
                crate::matrix::notification_layout::SHOW_SPACE.clone(),
                crate::settings::NOTIFICATION_SPACE_NAME,
            ),
            (
                crate::matrix::notification_layout::SHOW_SENDER_AVATAR.clone(),
                crate::settings::NOTIFICATION_SENDER_AVATAR,
            ),
            (
                self.imp().call_notices.clone(),
                crate::settings::CALL_NOTICE,
            ),
            (
                crate::matrix::notify_toast::SHOW_TEXT.clone(),
                crate::settings::WINDOWS_TOAST_TEXT,
            ),
            (
                crate::support::image_metadata::STRIP.clone(),
                crate::settings::STRIP_IMAGE_METADATA,
            ),
        ]
    }

    fn setup_notifications_pref(&self) {
        let flags = self.notification_flags();
        for (flag, key) in &flags {
            flag.store(key.get(), Ordering::Relaxed);
        }
        crate::settings::connect_changed(
            "notifications",
            crate::settings::NOTIFICATION_KEYS,
            move |_| {
                for (flag, key) in &flags {
                    flag.store(key.get(), Ordering::Relaxed);
                }
            },
        );
    }

    fn watch_settings_once(&self) -> bool {
        if self.imp().settings_watched.replace(true) {
            return false;
        }
        self.setup_notifications_pref();
        self.watch_skin();
        true
    }

    // The `appearance` layer can't call into widgets.
    fn watch_skin(&self) {
        crate::settings::connect_changed(
            "skin",
            crate::settings::SKIN_KEYS,
            weak!(self as app, move |_| app.restyle_room_tabs()),
        );
    }

    fn restyle_room_tabs(&self) {
        for window in self.windows() {
            for tab in crate::chat_window::room_tabs_of(&window) {
                tab.apply_room_look();
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Activation {
    Present,
    Reattach,
    Restore,
}

// A second `Client` on the same store rotates the running client's refresh token, which signs the
// account out.
fn activation(has_window: bool, has_session: bool) -> Activation {
    match (has_window, has_session) {
        (true, _) => Activation::Present,
        (false, true) => Activation::Reattach,
        (false, false) => Activation::Restore,
    }
}

pub(crate) fn open_room_from(widget: &impl IsA<gtk::Widget>, room_id: &str, stamp: u64) {
    crate::logging::warn_err(
        "open-room-after action not registered",
        widget
            .as_ref()
            .activate_action("app.open-room-after", Some(&after_variant(room_id, stamp))),
    );
}

pub(crate) fn open_room_when_done(room_id: &str, stamp: u64) {
    if let Some(app) = gio::Application::default() {
        app.activate_action("open-room-after", Some(&after_variant(room_id, stamp)));
    }
}

fn after_variant(room_id: &str, stamp: u64) -> glib::Variant {
    (room_id.to_owned(), stamp).to_variant()
}

pub(crate) fn open_room_now_from(widget: &impl IsA<gtk::Widget>, room_id: &str) {
    crate::logging::warn_err(
        "open-room action not registered",
        widget
            .as_ref()
            .activate_action("app.open-room", Some(&room_id.to_variant())),
    );
}

pub(crate) fn apply_color_scheme(scheme: crate::settings::ColorScheme) {
    adw::StyleManager::default().set_color_scheme(crate::appearance::system::scheme(scheme));
}

fn is_room_window(window: &gtk::Window) -> bool {
    window.is::<crate::chat_window::ChatWindow>()
        || window.is::<crate::window::MatrixClientWindow>()
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_room_windows_set_current() {
        use gtk::prelude::*;

        skip_without_gtk!();
        let app = crate::test_support::test_app();
        let chat = crate::chat_window::ChatWindow::new(&app);
        assert!(super::is_room_window(chat.upcast_ref()));
        let profile = adw::Window::new();
        assert!(!super::is_room_window(profile.upcast_ref()));
        let dialog = gtk::Window::new();
        assert!(!super::is_room_window(&dialog));
        chat.destroy();
    }

    use super::{activation, Activation};

    #[test]
    fn settings_listeners_are_added_once() {
        skip_without_gtk!();
        let app = crate::test_support::breve_app();
        assert!(app.watch_settings_once());
        assert!(!app.watch_settings_once());
    }

    #[test]
    fn notification_switch_sets_own_flag() {
        use crate::matrix::notification_layout::{SHOW_ROOM, SHOW_SENDER_AVATAR, SHOW_SPACE};
        use crate::settings::{
            NOTIFICATION_KEYS, NOTIFICATION_ROOM_NAME, NOTIFICATION_SENDER_AVATAR,
            NOTIFICATION_SPACE_NAME,
        };

        skip_without_gtk!();
        let app = crate::test_support::breve_app();
        let flags = app.notification_flags();
        for (_, key) in &flags {
            assert!(NOTIFICATION_KEYS.contains(&key.name), "{}", key.name);
        }
        let key_of = |flag: &std::sync::Arc<std::sync::atomic::AtomicBool>| {
            flags
                .iter()
                .find(|(own, _)| std::sync::Arc::ptr_eq(own, flag))
                .map(|(_, key)| key.name)
        };
        assert_eq!(key_of(&SHOW_ROOM), Some(NOTIFICATION_ROOM_NAME.name));
        assert_eq!(key_of(&SHOW_SPACE), Some(NOTIFICATION_SPACE_NAME.name));
        assert_eq!(
            key_of(&SHOW_SENDER_AVATAR),
            Some(NOTIFICATION_SENDER_AVATAR.name)
        );
        let imp = adw::subclass::prelude::ObjectSubclassIsExt::imp(&app);
        let s = crate::settings::NOTIFICATIONS_ENABLED;
        for (flag, key) in [
            (&imp.notifications_enabled, s),
            (
                &imp.notification_show_content,
                crate::settings::NOTIFICATION_SHOW_CONTENT,
            ),
            (&imp.call_notices, crate::settings::CALL_NOTICE),
            (
                &*crate::matrix::notification_image::SHOW_IMAGES,
                crate::settings::NOTIFICATION_IMAGES,
            ),
            (
                &*crate::matrix::notify_toast::SHOW_TEXT,
                crate::settings::WINDOWS_TOAST_TEXT,
            ),
            (
                &*crate::support::image_metadata::STRIP,
                crate::settings::STRIP_IMAGE_METADATA,
            ),
        ] {
            assert_eq!(key_of(flag), Some(key.name), "{}", key.name);
        }
    }

    #[test]
    fn room_search_shows_buddy_list() {
        use gtk::prelude::*;

        skip_without_gtk!();
        let app = crate::test_support::breve_app();
        let window = crate::window::MatrixClientWindow::new(&app);
        app.setup_window_actions(&window);
        window.set_visible(false);
        app.lookup_action("room-search")
            .expect("the action")
            .activate(None);
        assert!(window.is_visible());
        window.destroy();
    }

    #[test]
    fn second_activation_only_presents_window() {
        assert_eq!(activation(true, true), Activation::Present);
        assert_eq!(activation(true, false), Activation::Present);
    }

    #[test]
    fn reopened_window_reattaches_live_session() {
        assert_eq!(activation(false, true), Activation::Reattach);
    }

    #[test]
    fn first_activation_restores_saved_session() {
        assert_eq!(activation(false, false), Activation::Restore);
    }

    #[test]
    fn widget_open_without_app_noop() {
        skip_without_gtk!();
        let widget = gtk::Label::new(None);
        let before = crate::support::generation::start_open();
        super::open_room_from(&widget, "!a:example.org", before);
        super::open_room_now_from(&widget, "!a:example.org");
        assert!(crate::support::generation::is_latest_open(before));
    }

    #[test]
    fn join_end_carries_its_stamp() {
        let variant = super::after_variant("!a:example.org", 7);
        assert_eq!(variant.type_().as_str(), "(st)");
        assert_eq!(
            variant.get::<(String, u64)>(),
            Some(("!a:example.org".to_owned(), 7))
        );
    }
}
