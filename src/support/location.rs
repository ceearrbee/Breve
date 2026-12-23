use gettextrs::gettext;
use std::time::Duration;

const START_TIMEOUT: Duration = Duration::from_secs(300);

const PLACE_LIMIT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlaceFault {
    NoPortal,
    Refused,
    TimedOut,
    Busy,
}

impl PlaceFault {
    pub(crate) fn words(self) -> String {
        match self {
            Self::NoPortal => gettext(
                "Location services aren't available. Turn on Location Services in system settings.",
            ),
            Self::Refused => gettext("Permission to read location was denied."),
            Self::TimedOut => gettext("Timed out waiting for location. Try again."),
            Self::Busy => gettext("Already reading location."),
        }
    }
}

pub(crate) fn geo_for(latitude: f64, longitude: f64) -> Option<String> {
    ((-90.0..=90.0).contains(&latitude) && (-180.0..=180.0).contains(&longitude))
        .then(|| format!("geo:{latitude:.6},{longitude:.6}"))
}

// A second click waits for the reading that runs.
static READING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) async fn current_place() -> Result<String, PlaceFault> {
    use std::sync::atomic::Ordering;
    // Clears `READING` however the reading ends, including drop or panic.
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            READING.store(false, Ordering::Release);
        }
    }
    if READING.swap(true, Ordering::AcqRel) {
        return Err(PlaceFault::Busy);
    }
    let _done = Done;
    read_place().await
}

#[cfg(unix)]
fn fault_of_start(error: &ashpd::Error) -> PlaceFault {
    match error {
        ashpd::Error::Response(_) => PlaceFault::Refused,
        _ => PlaceFault::NoPortal,
    }
}

#[cfg(unix)]
async fn read_place() -> Result<String, PlaceFault> {
    use ashpd::desktop::location::{Accuracy, CreateSessionOptions, LocationProxy};

    let proxy = LocationProxy::new()
        .await
        .map_err(|_| PlaceFault::NoPortal)?;
    let session = proxy
        .create_session(CreateSessionOptions::default().set_accuracy(Accuracy::Street))
        .await
        .map_err(|_| PlaceFault::NoPortal)?;
    let result = first_place(&proxy, &session).await;
    let _ = session.close().await;
    result
}

#[cfg(unix)]
async fn first_place(
    proxy: &ashpd::desktop::location::LocationProxy,
    session: &ashpd::desktop::Session<ashpd::desktop::location::LocationProxy>,
) -> Result<String, PlaceFault> {
    use futures_util::StreamExt;
    let mut updates = proxy
        .receive_location_updated()
        .await
        .map_err(|_| PlaceFault::NoPortal)?;
    // A portal that never answers ends at the timeout, and the caller still closes the session.
    let started = tokio::time::timeout(
        START_TIMEOUT,
        proxy.start(
            session,
            None,
            ashpd::desktop::location::StartOptions::default(),
        ),
    )
    .await
    .map_err(|_| PlaceFault::TimedOut)?
    .map_err(|error| fault_of_start(&error))?;
    started.response().map_err(|error| fault_of_start(&error))?;
    let place = tokio::time::timeout(PLACE_LIMIT, updates.next())
        .await
        .map_err(|_| PlaceFault::TimedOut)?
        .ok_or(PlaceFault::NoPortal)?;
    geo_for(place.latitude(), place.longitude()).ok_or(PlaceFault::NoPortal)
}

#[cfg(windows)]
async fn read_place() -> Result<String, PlaceFault> {
    Err(PlaceFault::NoPortal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geo_uri_rejects_bad_numbers() {
        assert_eq!(
            geo_for(51.0447, -114.0719).as_deref(),
            Some("geo:51.044700,-114.071900")
        );
        assert_eq!(
            geo_for(90.0, 180.0).as_deref(),
            Some("geo:90.000000,180.000000")
        );
        assert_eq!(geo_for(91.0, 0.0), None);
        assert_eq!(geo_for(0.0, -181.0), None);
        assert_eq!(geo_for(f64::NAN, 0.0), None);
    }

    #[test]
    fn faults_have_own_words() {
        let faults = [
            PlaceFault::NoPortal,
            PlaceFault::Refused,
            PlaceFault::TimedOut,
            PlaceFault::Busy,
        ];
        let words: std::collections::HashSet<String> = faults.iter().map(|f| f.words()).collect();
        assert_eq!(words.len(), 4);
    }

    #[test]
    fn response_error_refused_else_missing() {
        let cancelled = ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled);
        assert_eq!(fault_of_start(&cancelled), PlaceFault::Refused);
        let other = ashpd::Error::Response(ashpd::desktop::ResponseError::Other);
        assert_eq!(fault_of_start(&other), PlaceFault::Refused);
        let bus = ashpd::Error::NoResponse;
        assert_eq!(fault_of_start(&bus), PlaceFault::NoPortal);
    }

    #[test]
    fn address_reads_back_via_command() {
        let uri = geo_for(48.8584, 2.2945).expect("a place");
        assert_eq!(
            crate::chat::geo_uri(&uri).as_deref(),
            Some("geo:48.8584,2.2945")
        );
    }
}
