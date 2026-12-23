#[cfg(unix)]
use ashpd::desktop::background::{BackgroundProxy, BackgroundRequestOptions};
#[cfg(unix)]
use gettextrs::gettext;

fn opens_at_login(asked: bool, granted: Option<bool>) -> bool {
    asked && granted == Some(true)
}

pub(crate) fn request(auto_start: bool, missed: impl FnOnce(bool) + 'static) {
    glib::spawn_future_local(async move {
        let granted = crate::support::runtime::spawn_tokio(ask(auto_start))
            .await
            .unwrap_or_default();
        if auto_start && !opens_at_login(auto_start, granted) {
            tracing::info!("portal did not allow start at login");
            missed(granted == Some(false));
        }
    });
}

pub(crate) fn renew() {
    request(crate::settings::open_at_login(), |refused| {
        if refused {
            crate::settings::set_open_at_login(false);
        }
    });
}

// `Some(false)` if the user refused autostart, `None` if it is off for another reason.
#[cfg(unix)]
async fn ask(auto_start: bool) -> Option<bool> {
    let reason = gettext("Keeping Breve running to receive messages");
    let own = as_breve().await;
    // A start with no profile named opens the default one. D-Bus activation would open Main.
    let program = crate::profile::launcher::Install::detect()
        .and_then(|install| install.login_command(own.is_some()));
    let options = BackgroundRequestOptions::default()
        .set_reason(reason.as_str())
        .set_auto_start(auto_start && program.is_some())
        .set_command(program)
        .set_dbus_activatable(false);
    let answer = async {
        let proxy = match own {
            Some(proxy) => proxy,
            None => BackgroundProxy::new().await?,
        };
        proxy.request_background(None, options).await?.response()
    };
    granted_of(answer.await.map(|answer| answer.auto_start()))
}

// The portal names the login entry after each profile's launcher. Registered as Breve, all profiles
// share one. A refused registration can spoil its connection, so don't reuse it for other portals.
#[cfg(unix)]
async fn as_breve() -> Option<BackgroundProxy> {
    if ashpd::is_sandboxed() {
        return None;
    }
    let registered = async {
        let connection = ashpd::zbus::Connection::session().await?;
        let id = ashpd::AppID::try_from(crate::config::APP_ID)?;
        ashpd::register_host_app_with_connection(connection.clone(), id).await?;
        BackgroundProxy::with_connection(connection).await
    };
    let registered: Result<_, ashpd::Error> = registered.await;
    match registered {
        Ok(proxy) => Some(proxy),
        Err(error) => {
            tracing::debug!(%error, "portal did not register Breve");
            None
        }
    }
}

#[cfg(unix)]
fn granted_of(answer: Result<bool, ashpd::Error>) -> Option<bool> {
    match answer {
        Ok(auto_start) => auto_start.then_some(true),
        Err(ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled)) => Some(false),
        Err(error) => {
            tracing::warn!(%error, "background portal request failed");
            None
        }
    }
}

#[cfg(windows)]
async fn ask(_: bool) -> Option<bool> {
    None
}

#[cfg(test)]
mod tests {
    use super::opens_at_login;

    #[test]
    fn only_granted_opens_at_login() {
        assert!(opens_at_login(true, Some(true)));
        assert!(!opens_at_login(true, Some(false)), "the user said no");
        assert!(!opens_at_login(true, None), "no portal");
        assert!(!opens_at_login(false, Some(true)), "not asked");
    }

    #[cfg(unix)]
    #[test]
    fn refusal_is_not_a_failure() {
        use ashpd::desktop::ResponseError;
        let answer = |error| super::granted_of(Err(ashpd::Error::Response(error)));
        assert_eq!(super::granted_of(Ok(true)), Some(true));
        assert_eq!(super::granted_of(Ok(false)), None, "entry not written");
        assert_eq!(answer(ResponseError::Cancelled), Some(false));
        assert_eq!(answer(ResponseError::Other), None);
        assert_eq!(super::granted_of(Err(ashpd::Error::NoResponse)), None);
    }
}
