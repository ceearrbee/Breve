pub(crate) mod consent;
#[cfg(any(test, feature = "web-embed"))]
mod gesture;
mod protocol;
#[cfg(any(test, feature = "web-embed"))]
mod registry;
mod session;

#[cfg(feature = "web-embed")]
mod bridge;
#[cfg(feature = "web-embed")]
mod host;
#[cfg(feature = "web-embed")]
mod window;

#[cfg(feature = "web-embed")]
pub(crate) use host::{account_widget_host, end, live_host, page_host, widget_host, WidgetHost};
#[cfg(feature = "web-embed")]
pub(crate) use protocol::Picked;
#[cfg(feature = "web-embed")]
pub(crate) use window::{host_in_window, present};

pub(crate) fn close_windows() {
    #[cfg(feature = "web-embed")]
    {
        host::stop_all();
        window::close_windows();
    }
}

#[cfg(feature = "web-embed")]
pub(crate) fn forget_account(user_id: &str) {
    use crate::support::paths::{cache_root, data_root, profile_dir};
    host::stop_account(user_id);
    let (data, cache, user) = (
        profile_dir(&data_root()),
        profile_dir(&cache_root()),
        user_id.to_owned(),
    );
    let delete = move || {
        crate::logging::warn_err(
            "failed to delete widget data",
            session::forget(&data, &cache, &user),
        );
    };
    // Delete at once, so nothing is left after a quit before the clear answers. The network process
    // keeps the cookie file open, hence the clear too.
    let web = window::forget_account(user_id);
    delete();
    let session = crate::matrix::current_session_generation();
    if let Some(manager) = web.and_then(|web| web.website_data_manager()) {
        manager.clear(
            webkit6::WebsiteDataTypes::ALL,
            glib::TimeSpan::from_seconds(0),
            gtk::gio::Cancellable::NONE,
            move |result| {
                crate::logging::warn_err("failed to clear widget data", result);
                // A sign-in since then may use the same folders again.
                if crate::matrix::no_session_since(session) {
                    delete();
                }
            },
        );
    }
    crate::settings::WIDGET_CONSENTS.set(&[]);
}
