use super::*;
use crate::support::generation::SharedGeneration;

pub(super) fn install_session_persistence(
    client: &Client,
    db_path: String,
    passphrase: String,
    origin: TokenOrigin,
) {
    let generation = begin_session_generation();
    install_save_callback(client, db_path, passphrase, generation);
    spawn_unknown_token_watcher(client, generation);
    spawn_token_rotation(client, generation, origin);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TokenOrigin {
    /// A refresh of a just signed-in session would revoke the access token under the first sync.
    Fresh,
    Stored,
}

// A dead client's 401 must not end the next session.
static SESSION_GENERATION: SharedGeneration = SharedGeneration::new();

pub(super) fn begin_session_generation() -> u64 {
    SESSION_GENERATION.bump()
}

pub(crate) fn retire_session_generation() {
    SESSION_GENERATION.bump();
}

fn is_current_generation(generation: u64) -> bool {
    SESSION_GENERATION.is_current(generation)
}

pub(crate) fn current_session_generation() -> u64 {
    SESSION_GENERATION.current()
}

pub(crate) fn session_is(generation: u64) -> bool {
    session_active() && is_current_generation(generation)
}

pub(crate) fn no_session_since(generation: u64) -> bool {
    !session_active() && is_current_generation(generation)
}

/// The SDK refreshes only after `M_UNKNOWN_TOKEN`, and a server can expire a refresh token before
/// that. It doesn't expose `expires_in`, so the period is fixed.
pub(super) const REFRESH_INTERVAL: Duration = Duration::from_hours(1);

#[derive(Debug, PartialEq, Eq)]
pub(super) enum RotationStep {
    Stop,
    Skip,
    Refresh,
}

/// A throttled server gets no refresh: a lost response would strand a single-use token.
pub(super) fn rotation_step(session_active: bool, throttled: bool) -> RotationStep {
    match (session_active, throttled) {
        (false, _) => RotationStep::Stop,
        (true, true) => RotationStep::Skip,
        (true, false) => RotationStep::Refresh,
    }
}

/// The first pass proves the stored refresh token. A failure changes nothing, and
/// [`spawn_unknown_token_watcher`] handles a real rejection.
pub(super) fn spawn_token_rotation(client: &Client, generation: u64, origin: TokenOrigin) {
    if !session_can_refresh(client.session_tokens()) {
        tracing::debug!("session has no refresh token; nothing to rotate");
        return;
    }

    let client = client.clone();
    crate::support::runtime::spawn_detached(async move {
        // The caller sets `SESSION_ACTIVE` only after sign-in, so the first pass has no gate.
        if origin == TokenOrigin::Stored {
            rotate_once(&client, "validated the stored refresh token").await;
        }

        loop {
            if !sleep_in_session(generation, REFRESH_INTERVAL).await {
                tracing::debug!("session ended; stopping token rotation");
                break;
            }
            match rotation_step(
                session_is(generation),
                crate::matrix::media_limiter::media_in_cooldown(),
            ) {
                RotationStep::Stop => {
                    tracing::debug!("session ended; stopping token rotation");
                    break;
                }
                RotationStep::Skip => {
                    tracing::debug!("server throttling; skipping rotation");
                }
                RotationStep::Refresh => {
                    rotate_once(&client, "rotated the refresh token").await;
                }
            }
        }
    });
}

const SESSION_CHECK: Duration = Duration::from_mins(1);

// Returns false if the session of `generation` ended first, and the caller then drops its client
// and stores.
async fn sleep_in_session(generation: u64, period: Duration) -> bool {
    let mut left = period;
    while !left.is_zero() {
        let step = left.min(SESSION_CHECK);
        tokio::time::sleep(step).await;
        left = left.saturating_sub(step);
        if !session_is(generation) {
            return false;
        }
    }
    true
}

pub(super) async fn rotate_once(client: &Client, success: &str) {
    match client.refresh_access_token().await {
        Ok(()) => tracing::info!("{success}"),
        Err(error) if refresh_failure_is_final(&error) => tracing::error!(
            %error,
            "the homeserver refused the refresh token; this session ends when the \
             current access token expires"
        ),
        Err(error) => {
            tracing::warn!(%error, "access token refresh failed; next round tries again");
        }
    }
}

pub(super) fn refresh_failure_is_final(error: &matrix_sdk::RefreshTokenError) -> bool {
    use matrix_sdk::authentication::oauth::error::RequestTokenError;
    use matrix_sdk::authentication::oauth::OAuthError;
    match error {
        matrix_sdk::RefreshTokenError::RefreshTokenRequired => true,
        matrix_sdk::RefreshTokenError::MatrixAuth(http) => {
            // A body with no Matrix error, such as a proxy's page, says nothing about the token.
            http.as_client_api_error().is_some_and(|api| {
                api.status_code.is_client_error()
                    && api.status_code.as_u16() != 429
                    && api.error_kind().is_some()
            })
        }
        matrix_sdk::RefreshTokenError::OAuth(error) => matches!(
            &**error,
            OAuthError::RefreshToken(RequestTokenError::ServerResponse(_))
        ),
    }
}

/// The SDK saves before the refresh returns. The reload callback returns the in-memory tokens, as
/// the live client is the truth.
pub(super) fn install_save_callback(
    client: &Client,
    db_path: String,
    passphrase: String,
    generation: u64,
) {
    let result = client.set_session_callbacks(
        Box::new(|client: Client| {
            client.session_tokens().ok_or_else(|| {
                Box::<dyn std::error::Error + Send + Sync>::from("no session tokens")
            })
        }),
        Box::new(move |client: Client| save_rotated(&client, &db_path, &passphrase, generation)),
    );
    match result {
        Ok(()) => tracing::debug!("registered crash-safe session save callback"),
        Err(error) => {
            tracing::warn!(%error, "session callbacks already set; token persistence may be stale");
        }
    }
}

/// A sign-out deleted the session, so an ended one saves nothing. A login isn't active yet, so the
/// generation alone decides.
pub(super) fn save_rotated(
    client: &Client,
    db_path: &str,
    passphrase: &str,
    generation: u64,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if !is_current_generation(generation) {
        tracing::debug!("rotated tokens of ended session not saved");
        return Ok(());
    }
    // The SDK calls this synchronously and `oo7` has no blocking API. Block until written.
    block_until_done(within_save_limit(
        SAVE_LIMIT,
        persist(client, db_path, passphrase),
    ))
    .map_err(SessionError::Io)
    .and_then(std::convert::identity)
    // Log the rotation, never a token, to explain a later `M_UNKNOWN_TOKEN`.
    .inspect(|()| tracing::info!("persisted rotated session tokens after refresh"))
    // The SDK only logs a save failure, leaving a retired refresh token in the keyring.
    .inspect_err(|error| {
        tracing::warn!(%error, "saving rotated session tokens failed");
        retry_save(
            client.clone(),
            db_path.to_owned(),
            passphrase.to_owned(),
            generation,
        );
    })
    .map_err(|error| Box::new(error) as Box<dyn std::error::Error + Send + Sync>)
}

// The SDK holds its refresh lock during the save, and a locked keyring can hang.
const SAVE_LIMIT: Duration = Duration::from_secs(10);

async fn within_save_limit(
    limit: Duration,
    save: impl std::future::Future<Output = Result<(), SessionError>>,
) -> Result<(), SessionError> {
    tokio::time::timeout(limit, save).await.unwrap_or_else(|_| {
        Err(SessionError::Io(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "the keyring did not answer in time",
        )))
    })
}

static SAVE_RETRY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(NO_RETRY);
const NO_RETRY: u64 = u64::MAX;

fn take_save_retry(generation: u64) -> bool {
    SAVE_RETRY.swap(generation, std::sync::atomic::Ordering::AcqRel) != generation
}

fn release_save_retry(generation: u64) {
    use std::sync::atomic::Ordering;
    let _owned_elsewhere =
        SAVE_RETRY.compare_exchange(generation, NO_RETRY, Ordering::AcqRel, Ordering::Acquire);
}

fn save_retry_pause(attempt: u32) -> Duration {
    let exponent = attempt.saturating_sub(1).min(16);
    Duration::from_secs(5)
        .saturating_mul(1 << exponent)
        .min(Duration::from_mins(5))
}

fn retry_save(client: Client, db_path: String, passphrase: String, generation: u64) {
    if !take_save_retry(generation) {
        return;
    }
    crate::support::runtime::spawn_detached(async move {
        let mut attempt = 0_u32;
        loop {
            attempt = attempt.saturating_add(1);
            tokio::time::sleep(save_retry_pause(attempt)).await;
            let (held, db, secret) = (&client, db_path.as_str(), passphrase.as_str());
            let saved = save_current(
                || session_is(generation),
                || held.session_tokens(),
                move || persist_tokens(held, db, secret),
            )
            .await;
            match saved {
                Ok(Saved::Written) => {
                    tracing::info!(attempt, "persisted session tokens after a failed save");
                    break;
                }
                Ok(Saved::SessionEnded) => break,
                Err(error) => tracing::warn!(%error, attempt, "saving session tokens failed again"),
            }
        }
        release_save_retry(generation);
    });
}

const SAVE_ROUNDS: u32 = 3;

#[derive(Debug, PartialEq, Eq)]
enum Saved {
    Written,
    SessionEnded,
}

// Saves until the written tokens match `current`, so a refresh during a slow write can't leave an
// older refresh token. `live` is checked before each write: after a sign-out or new sign-in a write
// would restore or replace the wrong entry.
async fn save_current<S, Fut>(
    live: impl Fn() -> bool,
    current: impl Fn() -> Option<SessionTokens>,
    mut save: S,
) -> Result<Saved, SessionError>
where
    S: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<SessionTokens, SessionError>>,
{
    for _ in 0..SAVE_ROUNDS {
        if !live() {
            return Ok(Saved::SessionEnded);
        }
        let written = save().await?;
        if current().is_none_or(|now| now == written) {
            return Ok(Saved::Written);
        }
    }
    Err(SessionError::Io(std::io::Error::other(
        "the session tokens changed during every save",
    )))
}

// On a multi-thread runtime worker `block_in_place` moves other tasks away. Elsewhere it panics, so
// a new thread runs `work` on its own runtime.
fn block_until_done<F>(work: F) -> std::io::Result<F::Output>
where
    F: std::future::Future + Send,
    F::Output: Send,
{
    use tokio::runtime::{Builder, Handle, RuntimeFlavor};

    if let Ok(handle) = Handle::try_current() {
        if handle.runtime_flavor() == RuntimeFlavor::MultiThread {
            return Ok(tokio::task::block_in_place(|| handle.block_on(work)));
        }
    }
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map(|runtime| runtime.block_on(work))
            })
            .join()
            // A panic payload can name a value, so it isn't logged.
            .unwrap_or_else(|_| Err(std::io::Error::other("the token write thread panicked")))
    })
}

const REFUSAL_WAIT: Duration = Duration::from_secs(5);

const REFUSAL_CHECK_LIMIT: Duration = Duration::from_secs(15);

// The client outlives a finished session by up to this long.
const WATCH_CHECK: Duration = Duration::from_secs(5);

// `M_UNKNOWN_TOKEN`, a final Matrix refresh failure or OAuth `invalid_grant` confirms. Timeouts,
// rate limits, 5xx and no connection prove nothing.
fn whoami_confirms_refusal(error: &matrix_sdk::HttpError) -> bool {
    use matrix_sdk::ruma::api::error::ErrorKind;
    use matrix_sdk::{HttpError, RefreshTokenError};
    match error {
        HttpError::Cached(inner) => whoami_confirms_refusal(inner),
        // The SDK ends a session on `invalid_grant` alone, and so does this.
        HttpError::RefreshToken(refresh @ RefreshTokenError::OAuth(_)) => {
            super::other_profile::is_invalid_grant(refresh)
        }
        HttpError::RefreshToken(refresh) => refresh_failure_is_final(refresh),
        other => matches!(
            other.client_api_error_kind(),
            Some(ErrorKind::UnknownToken(_))
        ),
    }
}

// The SDK sends `M_UNKNOWN_TOKEN` after any failed refresh (a lost connection too), and a lagging
// homeserver worker can refuse a valid token. So this waits `wait`, then asks `whoami` once. Only a
// refusal confirms.
async fn refusal_stands(client: &Client, generation: u64, wait: Duration) -> bool {
    tokio::time::sleep(wait).await;
    if !is_current_generation(generation) {
        return false;
    }
    let confirmed = match tokio::time::timeout(REFUSAL_CHECK_LIMIT, client.whoami()).await {
        Ok(Ok(_)) | Err(_) => false,
        Ok(Err(error)) => whoami_confirms_refusal(&error),
    };
    confirmed && is_current_generation(generation)
}

// Anything queued during the refusal check came from the token it found valid.
fn drain<T: Clone>(changes: &mut tokio::sync::broadcast::Receiver<T>) {
    use tokio::sync::broadcast::error::TryRecvError;
    while !matches!(
        changes.try_recv(),
        Err(TryRecvError::Empty | TryRecvError::Closed)
    ) {}
}

async fn next_change(
    changes: &mut tokio::sync::broadcast::Receiver<SessionChange>,
    generation: u64,
    period: Duration,
) -> Option<SessionChange> {
    loop {
        let received = tokio::time::timeout(period, changes.recv()).await;
        if !is_current_generation(generation) {
            tracing::debug!("client of ended session no longer watched");
            return None;
        }
        match received {
            Ok(Ok(change)) => return Some(change),
            Ok(Err(RecvError::Closed)) => return None,
            Ok(Err(RecvError::Lagged(_))) | Err(_) => {}
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Ended {
    generation: u64,
    soft_logout: bool,
}

// Last session whose refusal its watcher confirmed. The UI listener waits on it.
static REFUSED: std::sync::LazyLock<tokio::sync::watch::Sender<Option<Ended>>> =
    std::sync::LazyLock::new(|| tokio::sync::watch::channel(None).0);

fn announce(generation: u64, soft_logout: bool) {
    REFUSED.send_replace(Some(Ended {
        generation,
        soft_logout,
    }));
}

async fn park_then_announce(
    generation: u64,
    limit: Duration,
    park: impl std::future::Future<Output = Result<(), SessionError>>,
) {
    // A lagging worker can refuse a valid token, so the park keeps the stores' passphrase.
    match tokio::time::timeout(limit, park).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::warn!(%error, "failed to move rejected session aside"),
        Err(_) => tracing::warn!("keyring did not answer; rejected session stays in it"),
    }
    announce(generation, false);
}

pub(super) fn spawn_unknown_token_watcher(client: &Client, generation: u64) {
    let changes = client.subscribe_to_session_changes();
    let park = move || super::parked::park(move || is_current_generation(generation));
    crate::support::runtime::spawn_detached(watch_refusals(
        client.clone(),
        changes,
        generation,
        REFUSAL_WAIT,
        park,
    ));
}

// A hard rejection parks the entry first, while a soft logout keeps it for `relogin_same_device`.
async fn watch_refusals<P, Fut>(
    client: Client,
    mut changes: tokio::sync::broadcast::Receiver<SessionChange>,
    generation: u64,
    wait: Duration,
    park: P,
) where
    P: Fn() -> Fut,
    Fut: std::future::Future<Output = Result<(), SessionError>>,
{
    while let Some(change) = next_change(&mut changes, generation, WATCH_CHECK).await {
        let SessionChange::UnknownToken(data) = change else {
            continue;
        };
        if !refusal_stands(&client, generation, wait).await {
            tracing::info!("token refusal not confirmed; session stays");
            drain(&mut changes);
            continue;
        }
        end_confirmed(data.soft_logout, generation, park).await;
        break;
    }
}

async fn end_confirmed<P, Fut>(soft_logout: bool, generation: u64, park: P)
where
    P: Fn() -> Fut,
    Fut: std::future::Future<Output = Result<(), SessionError>>,
{
    if soft_logout {
        tracing::warn!("server asked account to authenticate again");
        announce(generation, true);
    } else {
        tracing::error!("server rejected access token; saved session moves aside");
        park_then_announce(generation, FORGET_LIMIT, park()).await;
    }
}

// `Some(true)` for a soft logout and `Some(false)` for a rejected token. `None` once the session is
// retired or the channel closes.
async fn expiry_signal(
    changes: &mut tokio::sync::broadcast::Receiver<SessionChange>,
    refused: &mut tokio::sync::watch::Receiver<Option<Ended>>,
    generation: u64,
    period: Duration,
) -> Option<bool> {
    loop {
        let ended = (*refused.borrow_and_update())
            .filter(|ended| ended.generation == generation && is_current_generation(generation));
        if let Some(ended) = ended {
            return Some(ended.soft_logout);
        }
        tokio::select! {
            change = next_change(changes, generation, period) => {
                change?;
            },
            moved = refused.changed() => {
                moved.ok()?;
            }
        }
    }
}

/// Yields `soft_logout` once when the server rejects the token. [`spawn_unknown_token_watcher`]
/// signals it after checking and parking a hard rejection.
pub(crate) fn listen_session_expired(client: &Client) -> mpsc::UnboundedReceiver<bool> {
    let (tx, rx) = mpsc::unbounded_channel();
    let mut changes = client.subscribe_to_session_changes();
    let mut refused = REFUSED.subscribe();
    let generation = SESSION_GENERATION.current();
    crate::support::runtime::spawn_detached(async move {
        let signal = expiry_signal(&mut changes, &mut refused, generation, WATCH_CHECK).await;
        if let Some(soft_logout) = signal {
            let _ = tx.send(soft_logout);
        }
    });
    rx
}

#[cfg(test)]
mod tests;
