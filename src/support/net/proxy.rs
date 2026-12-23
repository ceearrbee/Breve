//! The SDK ignores `ClientBuilder::proxy` once `http_client` is set, so each reqwest builder here
//! sets the proxy itself.

use gettextrs::gettext;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

// `HTTP_PROXY` covers `http://` only and leaves `https` to the desktop.
const ENV_PROXIES: [&str; 4] = ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"];

const LOCAL: &str = "localhost,127.0.0.1,::1,.localhost";

const SYSTEM_TTL: Duration = Duration::from_secs(300);

const UNUSABLE_TTL: Duration = Duration::from_secs(30);

const LOOKUP_LIMIT: Duration = Duration::from_secs(5);

pub(crate) const MAX_CACHE_ENTRIES: usize = 256;

/// `.invalid` never resolves (RFC 6761), so the request fails and nothing goes out direct.
pub(crate) const UNUSABLE_HOST: &str = "proxy-unusable.invalid";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    System,
    None,
    Manual(url::Url),
    /// Every client fails for it, so no request goes out direct.
    Unusable(ProxyFault),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ProxyFault {
    #[error("the proxy address is empty")]
    Empty,
    #[error("the proxy address isn't a valid address")]
    NotAnAddress,
    #[error("the proxy is not an HTTP proxy")]
    Kind,
    #[error("the proxy address contains a user name or password")]
    Password,
}

impl ProxyFault {
    pub(crate) fn words(self) -> String {
        match self {
            Self::Empty => gettext("Enter the proxy address."),
            Self::NotAnAddress => gettext("This isn't a valid proxy address."),
            Self::Kind => gettext("Only HTTP proxies are supported."),
            Self::Password => gettext(
                "Proxy usernames and passwords aren't supported. Remove them from the address.",
            ),
        }
    }
}

pub(crate) fn check_manual(text: &str) -> Result<url::Url, ProxyFault> {
    let text = text.trim();
    if text.is_empty() {
        return Err(ProxyFault::Empty);
    }
    let full = if text.contains("://") {
        text.to_owned()
    } else {
        format!("http://{text}")
    };
    let url = url::Url::parse(&full).map_err(|_| ProxyFault::NotAnAddress)?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(ProxyFault::Kind);
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err(ProxyFault::NotAnAddress);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(ProxyFault::Password);
    }
    Ok(url)
}

impl Choice {
    pub(crate) fn read(mode: &str, address: &str) -> Result<Self, ProxyFault> {
        match mode {
            "none" => Ok(Self::None),
            "manual" => check_manual(address).map(Self::Manual),
            _ => Ok(Self::System),
        }
    }

    pub(crate) fn stored(mode: &str, address: &str) -> Self {
        Self::read(mode, address).unwrap_or_else(Self::Unusable)
    }

    pub(crate) fn host(&self) -> Option<String> {
        match self {
            Self::Manual(url) => url.host_str().map(str::to_ascii_lowercase),
            _ => None,
        }
    }

    /// The SDK's own client knows only the environment and would skip a manual proxy, or use one
    /// where the user chose none.
    pub(crate) fn allows_fallback(&self) -> bool {
        matches!(self, Self::System)
    }
}

static CHOICE: OnceLock<Choice> = OnceLock::new();

pub(crate) fn set_choice(choice: Choice) {
    if CHOICE.set(choice).is_err() {
        tracing::warn!("proxy choice read before startup set it");
    }
}

pub(crate) fn choice() -> &'static Choice {
    CHOICE.get_or_init(|| Choice::System)
}

pub(crate) fn environment_names_a_proxy(read: impl Fn(&str) -> Option<String>) -> bool {
    ENV_PROXIES
        .iter()
        .filter_map(|name| read(name))
        .any(|value| !value.trim().is_empty())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ProxyLookup {
    Direct,
    Proxy(url::Url),
    Unusable,
}

impl ProxyLookup {
    pub(crate) fn target(&self) -> Option<url::Url> {
        match self {
            Self::Direct => None,
            Self::Proxy(url) => Some(url.clone()),
            Self::Unusable => url::Url::parse(&format!("http://{UNUSABLE_HOST}:9")).ok(),
        }
    }

    fn ttl(&self) -> Duration {
        if *self == Self::Unusable {
            UNUSABLE_TTL
        } else {
            SYSTEM_TTL
        }
    }
}

pub(crate) fn from_gio(entries: &[&str]) -> ProxyLookup {
    for entry in entries {
        if *entry == "direct://" {
            return ProxyLookup::Direct;
        }
        if entry.starts_with("http://") || entry.starts_with("https://") {
            return match url::Url::parse(entry) {
                Ok(url) if url.host_str().is_some_and(|host| !host.is_empty()) => {
                    ProxyLookup::Proxy(url)
                }
                _ => ProxyLookup::Unusable,
            };
        }
    }
    ProxyLookup::Unusable
}

pub(crate) fn bypass_list(read: impl Fn(&str) -> Option<String>) -> String {
    let extra: Vec<String> = ["NO_PROXY", "no_proxy"]
        .iter()
        .filter_map(|name| read(name))
        .flat_map(|value| {
            value
                .split(',')
                .map(|part| part.trim().to_owned())
                .collect::<Vec<_>>()
        })
        .filter(|part| !part.is_empty())
        .collect();
    if extra.is_empty() {
        LOCAL.to_owned()
    } else {
        format!("{LOCAL},{}", extra.join(","))
    }
}

pub(crate) fn bypasses(host: &str) -> bool {
    let host = host.trim_matches(['[', ']']).to_ascii_lowercase();
    host == "localhost" || host == "127.0.0.1" || host == "::1" || host.ends_with(".localhost")
}

/// A manual proxy that reqwest refuses is an error, so no request goes out direct.
pub(crate) fn apply(
    builder: reqwest::ClientBuilder,
    choice: &Choice,
) -> Result<reqwest::ClientBuilder, ProxyFault> {
    Ok(match choice {
        Choice::None => builder.no_proxy(),
        Choice::Unusable(fault) => return Err(*fault),
        Choice::Manual(url) => {
            let proxy = reqwest::Proxy::all(url.as_str()).map_err(|_| ProxyFault::NotAnAddress)?;
            let skip = bypass_list(|name| std::env::var(name).ok());
            builder.proxy(proxy.no_proxy(reqwest::NoProxy::from_string(&skip)))
        }
        Choice::System if environment_names_a_proxy(|name| std::env::var(name).ok()) => builder,
        Choice::System => builder.proxy(reqwest::Proxy::custom(system_proxy_for)),
    })
}

static SYSTEM_HOSTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub(crate) fn proxy_hosts() -> Vec<String> {
    let mut hosts: Vec<String> = choice().host().into_iter().collect();
    hosts.extend(crate::support::locks::lock(&SYSTEM_HOSTS).iter().cloned());
    hosts
}

pub(crate) async fn proxied(url: &url::Url) -> bool {
    match choice() {
        Choice::None | Choice::Unusable(_) => false,
        Choice::Manual(_) => url.host_str().is_some_and(|host| !bypasses(host)),
        Choice::System => {
            let url = url.clone();
            let lookup = tokio::task::spawn_blocking(move || system_proxy_for(&url).is_some());
            // `system_proxy_for` has its own limit, and this one covers a busy blocking pool.
            matches!(
                tokio::time::timeout(LOOKUP_LIMIT * 2, lookup).await,
                Ok(Ok(true))
            )
        }
    }
}

/// GIO is asked about scheme, host and port, never a path or a query.
pub(crate) fn lookup_key(url: &url::Url) -> Option<String> {
    let host = url.host_str()?;
    Some(match url.port() {
        Some(port) => format!("{}://{host}:{port}/", url.scheme()),
        None => format!("{}://{host}/", url.scheme()),
    })
}

type ProxyCache = Vec<(String, Instant, ProxyLookup)>;
static PROXY_CACHE: Mutex<ProxyCache> = Mutex::new(Vec::new());

pub(crate) fn remember(lookup_cache: &mut ProxyCache, key: String, lookup: ProxyLookup) {
    lookup_cache.retain(|(k, _, _)| *k != key);
    lookup_cache.push((key, Instant::now(), lookup));
    if lookup_cache.len() > MAX_CACHE_ENTRIES {
        let extra = lookup_cache.len() - MAX_CACHE_ENTRIES;
        lookup_cache.drain(..extra);
    }
}

fn fresh_cached(key: &str) -> Option<ProxyLookup> {
    fresh_in(&crate::support::locks::lock(&PROXY_CACHE), key)
}

fn fresh_in(lookup_cache: &ProxyCache, key: &str) -> Option<ProxyLookup> {
    let (_, at, cached) = lookup_cache.iter().find(|(k, _, _)| k == key)?;
    (at.elapsed() < cached.ttl()).then(|| cached.clone())
}

fn note_system_host(lookup: &ProxyLookup) {
    if let ProxyLookup::Proxy(proxy) = lookup {
        if let Some(host) = proxy.host_str() {
            add_host(&mut crate::support::locks::lock(&SYSTEM_HOSTS), host);
        }
    }
}

fn add_host(hosts: &mut Vec<String>, host: &str) {
    let host = host.to_ascii_lowercase();
    if !hosts.contains(&host) {
        hosts.push(host);
    }
}

// reqwest calls this in its connector on a runtime thread. The GIO call runs on its own thread and
// waits at most [`LOOKUP_LIMIT`].
fn system_proxy_for(url: &url::Url) -> Option<url::Url> {
    let host = url.host_str()?;
    if bypasses(host) {
        return None;
    }
    let key = lookup_key(url)?;
    if let Some(cached) = fresh_cached(&key) {
        return cached.target();
    }
    // On a runtime worker, the wait must move the worker's other tasks to another thread.
    let lookup = match tokio::runtime::Handle::try_current() {
        Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
            tokio::task::block_in_place(|| gio_lookup(&key))
        }
        _ => gio_lookup(&key),
    };
    note_system_host(&lookup);
    if lookup == ProxyLookup::Unusable {
        tracing::warn!("desktop proxy unusable; request not sent");
    }
    let target = lookup.target();
    remember(&mut crate::support::locks::lock(&PROXY_CACHE), key, lookup);
    target
}

fn gio_lookup(uri: &str) -> ProxyLookup {
    let (send, receive) = std::sync::mpsc::channel();
    let uri = uri.to_owned();
    let spawned = std::thread::Builder::new()
        .name("proxy-lookup".to_owned())
        .spawn(move || {
            use gtk::gio::prelude::*;
            let resolver = gtk::gio::ProxyResolver::default();
            let lookup = match resolver.lookup(&uri, gtk::gio::Cancellable::NONE) {
                Ok(found) => {
                    let entries: Vec<&str> = found.iter().map(gtk::glib::GString::as_str).collect();
                    from_gio(&entries)
                }
                Err(_) => ProxyLookup::Unusable,
            };
            let _ = send.send(lookup);
        });
    if spawned.is_err() {
        return ProxyLookup::Unusable;
    }
    receive
        .recv_timeout(LOOKUP_LIMIT)
        .unwrap_or(ProxyLookup::Unusable)
}

#[cfg(any(feature = "web-embed", test))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum WebProxy {
    Default,
    NoProxy,
    Custom(String),
}

#[cfg(any(feature = "web-embed", test))]
pub(crate) fn web_proxy(choice: &Choice) -> WebProxy {
    match choice {
        Choice::System => WebProxy::Default,
        Choice::None => WebProxy::NoProxy,
        Choice::Manual(url) => WebProxy::Custom(url.to_string()),
        Choice::Unusable(_) => WebProxy::Custom(
            ProxyLookup::Unusable
                .target()
                .map_or_else(String::new, |url| url.to_string()),
        ),
    }
}

#[cfg(feature = "web-embed")]
pub(crate) fn apply_to_web(session: &webkit6::NetworkSession) {
    match web_proxy(choice()) {
        WebProxy::Default => {}
        WebProxy::NoProxy => session.set_proxy_settings(webkit6::NetworkProxyMode::NoProxy, None),
        WebProxy::Custom(uri) => {
            let skip = bypass_list(|name| std::env::var(name).ok());
            let hosts: Vec<&str> = skip.split(',').collect();
            let settings = webkit6::NetworkProxySettings::new(Some(&uri), &hosts);
            session.set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&settings));
        }
    }
}

#[cfg(feature = "web-embed")]
pub(crate) fn ephemeral_web_session() -> webkit6::NetworkSession {
    let session = webkit6::NetworkSession::new_ephemeral();
    apply_to_web(&session);
    session
}

#[cfg(test)]
#[path = "proxy_tests.rs"]
mod tests;
