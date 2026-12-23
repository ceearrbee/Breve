use matrix_sdk::ruma::api::client::discovery::get_authorization_server_metadata::v1::{
    AuthorizationServerMetadata, Prompt,
};
use matrix_sdk::ruma::api::client::session::get_login_types::v3::LoginType;
use matrix_sdk::Client;

use super::SessionError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools)]
pub(crate) struct SignInMethods {
    pub password: bool,
    pub browser: bool,
    pub register: bool,
    pub sync: bool,
}

impl SignInMethods {
    pub(crate) const UNKNOWN: Self = Self {
        password: true,
        browser: true,
        register: false,
        sync: true,
    };
}

pub(crate) fn methods(oauth: bool, register: bool, types: &[LoginType]) -> SignInMethods {
    let password = types
        .iter()
        .any(|kind| matches!(kind, LoginType::Password(_)));
    let sso = types.iter().any(|kind| matches!(kind, LoginType::Sso(_)));
    SignInMethods {
        password,
        browser: oauth || sso,
        register,
        sync: true,
    }
}

// A failed request is an error, so a brief outage of an OAuth homeserver doesn't fall back to
// legacy SSO.
pub(super) async fn oauth_metadata(
    client: &Client,
) -> Result<Option<AuthorizationServerMetadata>, SessionError> {
    oauth_verdict(client.oauth().server_metadata().await)
}

fn oauth_verdict<T>(
    oauth_discovery: Result<T, matrix_sdk::authentication::oauth::error::OAuthDiscoveryError>,
) -> Result<Option<T>, SessionError> {
    use matrix_sdk::authentication::oauth::error::OAuthDiscoveryError;
    match oauth_discovery {
        Ok(metadata) => Ok(Some(metadata)),
        Err(OAuthDiscoveryError::NotSupported) => Ok(None),
        Err(OAuthDiscoveryError::Http(error)) => Err(SessionError::Http(error)),
        Err(error) => {
            tracing::warn!(%error, "homeserver OAuth metadata unusable");
            Ok(None)
        }
    }
}

// Mozilla's homeserver has OAuth and refuses `prompt=create`, so the prompt must be listed.
pub(super) fn lists_create(metadata: &AuthorizationServerMetadata) -> bool {
    metadata.prompt_values_supported.contains(&Prompt::Create)
}

pub(crate) async fn probe(homeserver: &str) -> Result<SignInMethods, SessionError> {
    let mut builder = Client::builder().server_name_or_homeserver_url(homeserver);
    if let Some(client) = crate::support::net::sdk_http_client().map_err(SessionError::Proxy)? {
        builder = builder.http_client(client);
    }
    let client = builder.build().await?;
    let oauth = oauth_metadata(&client).await?;
    let register = oauth.as_ref().is_some_and(lists_create);
    let types = client.matrix_auth().get_login_types().await?.flows;
    let supported = client.supported_versions().await?;
    let sync = matrix_sdk::sliding_sync::VersionBuilder::DiscoverUnstable
        .build(Some(&supported))
        .is_ok();
    Ok(SignInMethods {
        sync,
        ..methods(oauth.is_some(), register, &types)
    })
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::api::client::session::get_login_types::v3::{
        LoginType, PasswordLoginType, SsoLoginType, TokenLoginType,
    };

    use super::{lists_create, methods, oauth_verdict};
    use matrix_sdk::authentication::oauth::error::OAuthDiscoveryError;

    #[test]
    fn no_oauth_picks_legacy() {
        assert!(oauth_verdict(Ok(())).unwrap().is_some());
        assert!(oauth_verdict::<()>(Err(OAuthDiscoveryError::NotSupported))
            .unwrap()
            .is_none());
        let json = serde_json::from_str::<u8>("x").unwrap_err();
        assert!(oauth_verdict::<()>(Err(OAuthDiscoveryError::Json(json)))
            .unwrap()
            .is_none());
        let failed = crate::matrix::media_limiter::fixtures::api_error(
            matrix_sdk::ruma::exports::http::StatusCode::SERVICE_UNAVAILABLE,
            matrix_sdk::ruma::api::error::ErrorKind::Unknown,
            "down",
        );
        let matrix_sdk::Error::Http(http) = failed else {
            panic!("an HTTP error");
        };
        assert!(oauth_verdict::<()>(Err(OAuthDiscoveryError::Http(*http))).is_err());
    }

    #[test]
    fn browser_only_offers_no_password() {
        let types = [
            LoginType::Sso(SsoLoginType::default()),
            LoginType::Token(TokenLoginType::default()),
        ];
        let found = methods(true, false, &types);
        assert!(!found.password);
        assert!(found.browser);
    }

    #[test]
    fn password_homeserver_offers_password_alone() {
        let found = methods(
            false,
            false,
            &[LoginType::Password(PasswordLoginType::default())],
        );
        assert!(found.password);
        assert!(!found.browser);
    }

    #[test]
    fn oauth_homeserver_means_browser() {
        assert!(methods(true, false, &[]).browser);
    }

    #[test]
    fn account_creation_needs_listed_prompt() {
        let metadata = |prompts: &[&str]| {
            serde_json::from_value(serde_json::json!({
                "issuer": "https://example.org/",
                "authorization_endpoint": "https://example.org/authorize",
                "token_endpoint": "https://example.org/token",
                "registration_endpoint": "https://example.org/register",
                "revocation_endpoint": "https://example.org/revoke",
                "response_types_supported": ["code"],
                "grant_types_supported": ["authorization_code", "refresh_token"],
                "response_modes_supported": ["query", "fragment"],
                "code_challenge_methods_supported": ["S256"],
                "prompt_values_supported": prompts,
            }))
            .expect("the metadata parses")
        };
        assert!(lists_create(&metadata(&["login", "create"])));
        assert!(!lists_create(&metadata(&["login"])));
        assert!(!lists_create(&metadata(&[])));
    }
}
