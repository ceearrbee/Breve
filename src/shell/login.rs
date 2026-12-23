//! [`LoginView::connect_logged_in`] hands the SDK [`Client`] to a Rust closure, as a glib signal
//! can't carry it.

use gettextrs::gettext;
use std::cell::RefCell;

use crate::support::widgets::SetClass;
use adw::subclass::prelude::*;
use gtk::prelude::*;
use matrix_sdk::Client;

type LoggedInCallback = std::rc::Rc<dyn Fn(Client)>;

const PROBE_SETTLE_MS: u64 = 700;

mod imp {
    use super::*;
    use adw::prelude::EntryRowExt;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/io/github/ceearrbee/Breve/login.ui")]
    pub struct LoginView {
        #[template_child]
        pub app_icon: TemplateChild<gtk::Image>,
        #[template_child]
        pub homeserver_row: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub username_row: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub password_row: TemplateChild<adw::PasswordEntryRow>,
        #[template_child]
        pub error_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub keyring_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub login_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub sso_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub create_button: TemplateChild<gtk::Button>,
        pub creating: std::cell::Cell<bool>,
        pub from_servers: std::cell::Cell<bool>,
        #[template_child]
        pub spinner: TemplateChild<adw::Spinner>,
        #[template_child]
        pub cancel_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub pages: TemplateChild<gtk::Stack>,
        #[template_child]
        pub have_account_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub new_account_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub server_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub servers_back_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub form_back_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub account_group: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub browser_note: TemplateChild<gtk::Label>,
        #[template_child]
        pub forgot_button: TemplateChild<gtk::Button>,

        pub(crate) busy: std::cell::Cell<bool>,
        pub(crate) probe_generation: crate::support::generation::Generation,
        pub probe_trigger: std::cell::OnceCell<Box<dyn Fn()>>,

        pub on_logged_in: RefCell<Option<LoggedInCallback>>,

        pub stop_browser: RefCell<Option<tokio::sync::oneshot::Sender<()>>>,

        /// The user agreed to replace the saved session, for the next attempt only.
        pub replace_saved: std::cell::Cell<bool>,
    }

    impl std::fmt::Debug for LoginView {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("LoginView").finish_non_exhaustive()
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for LoginView {
        const NAME: &'static str = "LoginView";
        type Type = super::LoginView;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for LoginView {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            crate::appearance::follow_scale(&*self.app_icon, 72, gtk::Image::set_pixel_size);

            obj.seed_homeserver(&crate::settings::LAST_HOMESERVER.get());

            self.login_button
                .connect_clicked(weak!(obj, move |_| obj.start_password_login()));
            self.sso_button.connect_clicked(weak!(obj, move |_| {
                obj.imp().creating.set(false);
                obj.start_browser_login();
            }));
            self.create_button.connect_clicked(weak!(obj, move |_| {
                obj.imp().creating.set(true);
                obj.start_browser_login();
            }));
            self.cancel_button
                .connect_clicked(weak!(obj, move |_| obj.stop_browser_login()));

            for row in [
                self.username_row.upcast_ref::<adw::EntryRow>(),
                self.password_row.upcast_ref(),
            ] {
                row.connect_entry_activated(weak!(obj, move |_| obj.submit()));
            }
            self.homeserver_row
                .connect_entry_activated(weak!(obj, move |_| obj.submit()));

            self.homeserver_row.connect_changed(weak!(obj, move |_| {
                // An answer about the old address no longer counts.
                obj.imp().probe_generation.bump();
                obj.edited();
                obj.queue_probe();
            }));
            for row in [
                self.username_row.upcast_ref::<adw::EntryRow>(),
                self.password_row.upcast_ref(),
            ] {
                row.connect_changed(weak!(obj, move |_| obj.edited()));
            }
            obj.refresh_buttons();
            // Probe when mapped, so a view that is never shown sends no request.
            obj.connect_map(super::LoginView::probe_homeserver);

            self.forgot_button
                .connect_clicked(weak!(obj, move |_| obj.start_password_reset()));
            obj.setup_start(&crate::settings::LAST_HOMESERVER.get());
        }
    }

    impl WidgetImpl for LoginView {}
    impl BinImpl for LoginView {}
}

glib::wrapper! {
    pub struct LoginView(ObjectSubclass<imp::LoginView>)
        @extends gtk::Widget, adw::Bin,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for LoginView {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl LoginView {
    pub fn connect_logged_in<F: Fn(Client) + 'static>(&self, callback: F) {
        self.imp()
            .on_logged_in
            .replace(Some(std::rc::Rc::new(callback)));
    }

    pub(super) fn set_busy(&self, busy: bool) {
        let imp = self.imp();
        imp.busy.set(busy);
        imp.spinner.set_visible(busy);
        self.refresh_buttons();
        imp.homeserver_row.set_sensitive(!busy);
        imp.username_row.set_sensitive(!busy);
        imp.password_row.set_sensitive(!busy);
        imp.form_back_button.set_visible(!busy);
        if busy {
            self.hide_error();
        }
    }

    fn edited(&self) {
        self.hide_error();
        self.refresh_buttons();
    }

    fn refresh_buttons(&self) {
        let imp = self.imp();
        let homeserver = !imp.busy.get() && !imp.homeserver_row.text().trim().is_empty();
        imp.sso_button.set_sensitive(homeserver);
        imp.create_button.set_sensitive(homeserver);
        imp.forgot_button.set_sensitive(homeserver);
        imp.login_button.set_sensitive(password_ready(
            homeserver,
            &imp.username_row.text(),
            &imp.password_row.text(),
        ));
    }

    pub(super) fn show_error(&self, message: &str) {
        let label = &self.imp().error_label;
        label.set_label(message);
        label.set_visible(true);
        let high = gtk::AccessibleAnnouncementPriority::High;
        crate::support::announce::announce(&**label, message, high);
    }

    fn queue_probe(&self) {
        let trigger = self.imp().probe_trigger.get_or_init(|| {
            let view = self.downgrade();
            Box::new(crate::support::debounce::settle(
                PROBE_SETTLE_MS,
                move || {
                    if let Some(view) = view.upgrade() {
                        view.probe_homeserver();
                    }
                },
            ))
        });
        trigger();
    }

    fn probe_homeserver(&self) {
        let imp = self.imp();
        let generation = imp.probe_generation.bump();
        let field = imp.homeserver_row.text();
        let homeserver = homeserver_for(&field, &field);
        if !worth_probing(&homeserver) {
            self.show_methods(crate::matrix::SignInMethods::UNKNOWN);
            return;
        }
        crate::support::widgets::on_tokio_ok(
            self,
            async move { crate::matrix::probe_sign_in(&homeserver).await },
            move |view, result| {
                if !view.imp().probe_generation.is_current(generation) {
                    return;
                }
                let methods = result.unwrap_or_else(|error| {
                    tracing::debug!(%error, "homeserver probe failed");
                    crate::matrix::SignInMethods::UNKNOWN
                });
                view.show_methods(methods);
            },
        );
    }

    pub(crate) fn show_methods(&self, mut methods: crate::matrix::SignInMethods) {
        let imp = self.imp();
        let no_sync = gettext(
            "This homeserver doesn't support sliding sync, which Breve needs. Use another homeserver, or ask its admin to update it.",
        );
        if !methods.sync {
            (methods.password, methods.browser, methods.register) = (false, false, false);
            self.show_error(&no_sync);
        } else if imp.error_label.label() == no_sync {
            self.hide_error();
        }
        imp.account_group.set_visible(methods.password);
        imp.login_button.set_visible(methods.password);
        imp.forgot_button.set_visible(methods.password);
        imp.sso_button.set_visible(methods.browser);
        imp.create_button.set_visible(methods.register);
        imp.browser_note
            .set_visible(methods.browser && !methods.password);
        imp.sso_button
            .set_class("suggested-action", !methods.password);
    }

    pub(crate) fn explain_return(
        &self,
        reason: Return,
        user_id: Option<&str>,
        homeserver: Option<&str>,
    ) {
        let imp = self.imp();
        self.show_page(super::login_start::FORM);
        if let Some(homeserver) = homeserver {
            imp.homeserver_row.set_text(homeserver);
        }
        if let Some(user_id) = user_id {
            imp.username_row.set_text(user_id);
            imp.password_row.grab_focus();
        }
        match reason {
            Return::RestoreFailed(kind) => self.show_failure(&return_message(reason), kind),
            Return::Expired => self.show_error(&return_message(reason)),
        }
    }

    /// A password left in the form is visible to anyone at the machine, and Enter signs in again
    /// with it.
    pub(crate) fn clear_password(&self) {
        self.imp().password_row.set_text("");
    }

    fn finish(&self, result: Result<Client, crate::matrix::SessionError>, way: Way) {
        self.set_busy(false);
        match result {
            Ok(client) => {
                // A failed attempt, or the replace-saved question, keeps the password for a retry.
                self.clear_password();
                // The callback starts the session. Hold no borrow of the cell while it runs.
                let callback = self.imp().on_logged_in.borrow().clone();
                if let Some(callback) = callback {
                    callback(client);
                }
            }
            Err(error) if error.kind() == crate::matrix::FailureKind::SavedSessionPresent => {
                self.ask_replace_saved(way);
            }
            Err(error) => {
                tracing::warn!(%error, "sign-in failed");
                self.show_failure(&failure_message(error.kind()), error.kind());
            }
        }
    }

    fn ask_replace_saved(&self, way: Way) {
        let (heading, body, confirm) = replace_copy();
        crate::support::widgets::confirm(
            self,
            &heading,
            &body,
            &confirm,
            weak!(self as view, move || {
                view.imp().replace_saved.set(true);
                match way {
                    Way::Password => view.start_password_login(),
                    Way::Browser => view.start_browser_login(),
                    Way::Create => {
                        view.imp().creating.set(true);
                        view.start_browser_login();
                    }
                }
            }),
        );
    }

    fn seed_homeserver(&self, last: &str) {
        self.imp().homeserver_row.set_text(last);
        self.refresh_buttons();
    }

    fn submit(&self) {
        use super::login_enter::{enter_step, Enter};
        let imp = self.imp();
        let step = enter_step(
            imp.sso_button.is_sensitive(),
            imp.account_group.is_visible(),
            imp.sso_button.is_visible(),
            &imp.username_row.text(),
            &imp.password_row.text(),
        );
        match step {
            Enter::Nothing => {}
            Enter::Browser => self.start_browser_login(),
            Enter::FocusUsername => {
                imp.username_row.grab_focus();
            }
            Enter::FocusPassword => {
                imp.password_row.grab_focus();
            }
            Enter::Password => self.start_password_login(),
        }
    }

    // A new or isolated profile starts at sign-in, so it needs the parent password. A cancelled
    // prompt must leave no sign-up or replace flag behind.
    pub(super) fn guarded(&self, again: fn(&Self)) -> bool {
        if !crate::support::parent_prompt::asks() {
            return false;
        }
        let imp = self.imp();
        let flags = (
            imp.creating.replace(false),
            imp.replace_saved.replace(false),
        );
        let view = self.downgrade();
        crate::support::parent_prompt::guard(self.upcast_ref(), move || {
            if let Some(view) = view.upgrade() {
                view.imp().creating.set(flags.0);
                view.imp().replace_saved.set(flags.1);
                again(&view);
            }
        })
    }

    fn start_password_login(&self) {
        if self.guarded(Self::start_password_login) {
            return;
        }
        let imp = self.imp();
        let homeserver = imp.homeserver_row.text().to_string();
        let mut username = imp.username_row.text().to_string();
        let password = imp.password_row.text().to_string();
        if username.trim().is_empty() && is_user_id(&homeserver) {
            homeserver.trim().clone_into(&mut username);
            imp.username_row.set_text(&username);
        }

        if let Err(error) = validate_credentials(&homeserver, &username, &password) {
            self.show_error(&credential_message(&error));
            return;
        }
        let homeserver = homeserver_for(&homeserver, &username);
        let username = username.trim().to_owned();
        if imp.homeserver_row.text() != homeserver {
            imp.homeserver_row.set_text(&homeserver);
        }
        crate::settings::LAST_HOMESERVER.set(&homeserver);

        let replace_saved = imp.replace_saved.replace(false);
        self.set_busy(true);
        glib::spawn_future_local(weak!(self as view, async move {
            let future = async move {
                crate::matrix::login_password(&homeserver, &username, &password, replace_saved)
                    .await
            };
            let result = crate::support::runtime::spawn_tokio_try(future).await;
            view.finish(result, Way::Password);
        }));
    }

    pub(super) fn start_browser_login(&self) {
        if self.guarded(Self::start_browser_login) {
            return;
        }
        let homeserver = self.imp().homeserver_row.text().to_string();
        if let Err(error) = require(&homeserver, CredentialError::Homeserver) {
            self.show_error(&credential_message(&error));
            return;
        }
        let homeserver = homeserver_for(&homeserver, &homeserver);
        let replace_saved = self.imp().replace_saved.replace(false);
        // Read once, so a later sign-in by Enter or another method doesn't create an account.
        let create = self.imp().creating.replace(false);
        if !create {
            crate::settings::LAST_HOMESERVER.set(&homeserver);
        }
        self.set_busy(true);
        let (stop, stopped) = tokio::sync::oneshot::channel();
        self.imp().stop_browser.replace(Some(stop));
        self.imp().cancel_button.set_visible(true);
        self.imp().cancel_button.grab_focus();
        // Weak: a closed window frees the view, and its dropped `stop_browser` ends the wait.
        let view = self.downgrade();
        glib::spawn_future_local(async move {
            let future = async move {
                let login = std::pin::pin!(crate::matrix::login_browser(
                    &homeserver,
                    replace_saved,
                    create,
                    open_in_browser
                ));
                match futures_util::future::select(login, stopped).await {
                    futures_util::future::Either::Left((result, _)) => Some(result),
                    futures_util::future::Either::Right(_) => None,
                }
            };
            let outcome = crate::support::runtime::spawn_tokio(future)
                .await
                .unwrap_or(Some(Err(crate::matrix::SessionError::NoSession)));
            if let Some(view) = view.upgrade() {
                let way = if create { Way::Create } else { Way::Browser };
                view.browser_ended(outcome, way);
            }
        });
    }

    pub(super) fn browser_ended(
        &self,
        outcome: Option<Result<Client, crate::matrix::SessionError>>,
        way: Way,
    ) {
        let imp = self.imp();
        imp.cancel_button.set_visible(false);
        imp.stop_browser.replace(None);
        self.set_busy(false);
        if let Some(Ok(_)) = outcome {
            let field = imp.homeserver_row.text();
            crate::settings::LAST_HOMESERVER.set(&homeserver_for(&field, &field));
        } else {
            imp.homeserver_row.grab_focus();
        }
        if let Some(result) = outcome {
            self.finish(result, way);
        }
    }

    fn stop_browser_login(&self) {
        if let Some(stop) = self.imp().stop_browser.take() {
            let _ = stop.send(());
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    Password,
    Browser,
    Create,
}

fn replace_copy() -> (String, String, String) {
    (
        gettext("Delete the saved session?"),
        gettext(
            "Signing in replaces the saved session on this device and deletes its encryption keys. Encrypted messages may stay locked until you enter your recovery key.",
        ),
        gettext("Delete and Sign In"),
    )
}

#[derive(Debug, PartialEq, Eq)]
enum CredentialError {
    Homeserver,
    Username,
    Password,
}

// A password of only spaces counts.
fn password_ready(homeserver: bool, username: &str, password: &str) -> bool {
    homeserver && !username.trim().is_empty() && !password.is_empty()
}

fn require(value: &str, missing: CredentialError) -> Result<(), CredentialError> {
    if value.trim().is_empty() {
        Err(missing)
    } else {
        Ok(())
    }
}

// The password keeps its spaces.
fn validate_credentials(
    homeserver: &str,
    username: &str,
    password: &str,
) -> Result<(), CredentialError> {
    require(homeserver, CredentialError::Homeserver)?;
    require(username, CredentialError::Username)?;
    if password.is_empty() {
        return Err(CredentialError::Password);
    }
    Ok(())
}

fn is_user_id(text: &str) -> bool {
    matrix_sdk::ruma::OwnedUserId::try_from(text.trim()).is_ok()
}

fn worth_probing(field: &str) -> bool {
    let field = field.trim();
    let address = if field.contains("://") {
        field.to_owned()
    } else {
        format!("https://{field}")
    };
    match url::Url::parse(&address)
        .ok()
        .and_then(|url| url.host().map(|host| host.to_owned()))
    {
        Some(url::Host::Domain(name)) => {
            name == "localhost" || name.trim_end_matches('.').contains('.')
        }
        Some(url::Host::Ipv4(_) | url::Host::Ipv6(_)) => true,
        None => false,
    }
}

/// A full user ID overrides a field that points at another host. A field at that server, or a host
/// under it, is kept.
pub(super) fn homeserver_for(field: &str, username: &str) -> String {
    let field = field.trim();
    let Ok(user) = matrix_sdk::ruma::OwnedUserId::try_from(username.trim()) else {
        return field.to_owned();
    };
    let server = user.server_name().host().to_ascii_lowercase();
    // Parse as the SDK does, so `#`, `?`, `\` and userinfo can't hide the real host.
    let host = if field.contains("://") {
        url::Url::parse(field)
    } else {
        url::Url::parse(&format!("https://{field}"))
    }
    .ok()
    .and_then(|url| url.host_str().map(str::to_owned))
    .unwrap_or_default();
    if host == server || host.ends_with(&format!(".{server}")) {
        field.to_owned()
    } else {
        user.server_name().to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Return {
    Expired,
    RestoreFailed(crate::matrix::FailureKind),
}

pub(crate) fn failure_message(kind: crate::matrix::FailureKind) -> String {
    use crate::matrix::FailureKind as K;
    match kind {
        K::WrongCredentials => gettext("The username or password is incorrect."),
        K::Deactivated => gettext("This account is deactivated."),
        K::Locked => gettext(
            "The homeserver admin has locked this account. Ask the admin to unlock it.",
        ),
        K::Suspended => gettext(
            "The homeserver admin has suspended this account. You can read messages but can't send them.",
        ),
        K::UnknownServer => gettext(
            "Couldn't find a homeserver at this address. Check that the address is correct.",
        ),
        K::Network => gettext(
            "Couldn't reach the homeserver. Check the address and your network connection.",
        ),
        K::ServerDown => {
            gettext("The homeserver isn't answering. Try again later.")
        }
        K::RateLimited => gettext(
            "The homeserver received too many attempts. Wait a minute, then try again.",
        ),
        K::Unsupported => gettext(
            "This homeserver doesn't allow this sign-in method. Use another method.",
        ),
        K::Keyring => gettext(
            "Couldn't access the system keyring. Unlock it and try again.",
        ),
        K::NoKeyring => gettext(
            "No system keyring found. Start a keyring service, such as GNOME Keyring, and try again.",
        ),
        K::StoredSession => {
            gettext("Couldn't read the saved session on this device.")
        }
        K::Cancelled => gettext("You stopped the browser sign-in."),
        K::NoBrowser => gettext("Couldn't open the sign-in page in a browser."),
        K::SavedSessionPresent => {
            gettext(
                "This device already has a saved session. To replace it, sign in again and select Delete and Sign In.",
            )
        }
        K::Proxy => gettext(
            "Invalid proxy setting. Check Proxy in Settings, Privacy and Network.",
        ),
        K::Other => gettext(
            "The sign-in failed. Try again. If it fails again, the log in Settings, Advanced has the details.",
        ),
    }
}

fn return_message(reason: Return) -> String {
    match reason {
        Return::Expired => gettext("Your session ended. Sign in again to continue."),
        Return::RestoreFailed(kind) => gettext("Breve can't open your saved session. {reason}")
            .replace("{reason}", &failure_message(kind)),
    }
}

fn credential_message(error: &CredentialError) -> String {
    match error {
        CredentialError::Homeserver => gettext("Enter a homeserver."),
        CredentialError::Username => gettext("Enter a username."),
        CredentialError::Password => gettext("Enter a password."),
    }
}

// Sends the launch to the GTK main thread. On `false` the login doesn't wait for a redirect that
// can't arrive.
fn open_in_browser(url: String) -> impl std::future::Future<Output = bool> + Send {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    // Only web URLs open, as the homeserver supplies this URL.
    if crate::support::uri::is_web(&url) {
        glib::MainContext::default().invoke(move || {
            crate::support::uri::open_and_report(&url, move |opened| {
                let _ = sender.send(opened);
            });
        });
    } else {
        tracing::warn!("sign-in page is not a web address; not opened");
    }
    async move { receiver.await.unwrap_or(false) }
}

#[cfg(test)]
#[path = "login_tests.rs"]
mod tests;
