//! Integration tests: OAuth sign-in against a live server: discovery,
//! dynamic registration, the PKCE code flow through the loopback redirect,
//! the token exchange, JMAP with the access token, and refresh.
//!
//! Discovery runs against any server under test (Fastmail by default). The
//! sign-in needs someone to sign in on the server's page. Against Stalwart
//! the test does that itself, through the API Stalwart's own sign-in page
//! calls (`/api/auth`), as `NEVERLIGHT_MAIL_USER` with password
//! `NEVERLIGHT_MAIL_JMAP_TOKEN`. Those tests are ignored unless asked for;
//! `just test-stalwart` asks, and nothing can sign in to Fastmail (#42).

use std::time::{Duration, Instant};

use neverlight_mail_core::account_identity::ServerIdentity;
use neverlight_mail_core::error::{ConnectError, Recovery};
use neverlight_mail_core::mailbox;
use neverlight_mail_core::session::{JmapSession, OAUTH_SCOPE, SIGN_IN_SCOPES};
use neverlight_mail_core::setup::{
    Credential, GrantReceiver, OAuthGrant, key_fingerprint, seal_grant,
};
use neverlight_mail_oauth::{
    AppInfo, LocalServerRedirect, OAuthError, OAuthFlow, OAuthRedirectHandler, Redirect,
    ScopeRequest, discover_oauth_metadata, http_client_builder, refresh_access_token,
};
use neverlight_mail_test_support::session_url;

#[tokio::test]
async fn discovers_the_authorization_server_for_the_session_url() {
    let url = session_url();

    let found = discover_oauth_metadata(&url).await.expect("discovery");
    let md = &found.metadata;
    eprintln!(
        "{url}: resource {}, issuer {}, scopes {:?}",
        found.resource, md.issuer, md.scopes_supported
    );

    assert!(
        url.starts_with(&found.resource),
        "the resource indicator should cover the session URL: {}",
        found.resource
    );
    for endpoint in [
        &md.issuer,
        &md.authorization_endpoint,
        &md.token_endpoint,
        &md.registration_endpoint,
    ] {
        assert!(endpoint.starts_with("https://"), "{endpoint} isn't https");
    }
    assert!(
        md.scopes_supported.iter().any(|s| s == OAUTH_SCOPE),
        "the server doesn't list {OAUTH_SCOPE}: {:?}",
        md.scopes_supported
    );
}

#[tokio::test]
#[ignore = "drives Stalwart's own sign-in page: just test-stalwart runs it"]
async fn signs_in_then_refreshes() {
    let sign_in = StalwartSignIn::from_env(Consent::Allow).await;
    let url = session_url();

    let flow = OAuthFlow::discover_and_register(&url, &app_info(&sign_in), SIGN_IN_SCOPES)
        .await
        .expect("discover and register");
    // The protected_resources entry for the session URL (-08 §5.2):
    // Stalwart lists its origin.
    assert!(
        url.starts_with(flow.resource()),
        "the resource sent should cover the session URL: {}",
        flow.resource()
    );

    let tokens = flow.authorize(&sign_in).await.expect("authorize");
    assert!(
        tokens.scope.split_whitespace().any(|s| s == OAUTH_SCOPE),
        "granted scope: {}",
        tokens.scope
    );
    let refresh_token = tokens.refresh_token.clone().expect("a refresh token");

    let (session, client) = JmapSession::connect_with_token(&url, &tokens.access_token)
        .await
        .expect("JMAP session with the access token");
    let identity = ServerIdentity::fetch_with_token(&url, &tokens.access_token)
        .await
        .expect("server identity");
    assert_eq!(
        identity.username, sign_in.user,
        "the session names the signed-in user"
    );
    assert_eq!(identity.account_id, session.account_id);
    let folders = mailbox::fetch_all(&client).await.expect("mailboxes");
    assert!(!folders.is_empty(), "should see the user's mailboxes");

    let refreshed = refresh_access_token(
        flow.token_endpoint(),
        flow.client_id(),
        &refresh_token,
        ScopeRequest {
            required: OAUTH_SCOPE,
            optional: &tokens.scope,
        },
        flow.resource(),
    )
    .await
    .expect("refresh");
    assert_ne!(refreshed.access_token, tokens.access_token, "a new token");

    let (_session, client) = JmapSession::connect_with_token(&url, &refreshed.access_token)
        .await
        .expect("JMAP session with the refreshed token");
    mailbox::fetch_all(&client)
        .await
        .expect("mailboxes with the refreshed token");

    // A refresh token the server doesn't know is a refused grant: only a
    // new sign-in fixes it (#14).
    let refused = refresh_access_token(
        flow.token_endpoint(),
        flow.client_id(),
        "not-a-refresh-token",
        ScopeRequest::required(OAUTH_SCOPE),
        flow.resource(),
    )
    .await
    .expect_err("an unknown refresh token is refused");
    let OAuthError::Token { ref error, .. } = refused else {
        panic!("expected a token endpoint refusal, got {refused}");
    };
    assert_eq!(error.as_deref(), Some("invalid_grant"), "{refused}");
    assert_eq!(
        ConnectError::Refresh(refused).recovery(),
        Recovery::NeedsCredentials
    );
}

/// #151: a desktop signs in for a host with no browser and seals the grant
/// to the host's one-time key; the host opens it, renews it, and is signed
/// in with tokens of its own.
#[tokio::test]
#[ignore = "drives Stalwart's own sign-in page: just test-stalwart runs it"]
async fn a_grant_sealed_for_another_host_signs_in_there() {
    let sign_in = StalwartSignIn::from_env(Consent::Allow).await;
    let url = session_url();
    let flow = OAuthFlow::discover_and_register(&url, &app_info(&sign_in), SIGN_IN_SCOPES)
        .await
        .expect("discover and register");
    let tokens = flow.authorize(&sign_in).await.expect("authorize");
    let travelled = tokens.refresh_token.clone().expect("a refresh token");
    let grant = OAuthGrant {
        issuer: flow.issuer().to_string(),
        client_id: flow.client_id().to_string(),
        resource: flow.resource().to_string(),
        token_endpoint: flow.token_endpoint().to_string(),
        access_token: tokens.access_token.clone(),
        refresh_token: travelled.clone(),
        scope: tokens.scope.clone(),
    };

    let host = GrantReceiver::new();
    assert_eq!(key_fingerprint(&host.key()).unwrap(), host.fingerprint());
    let blob = seal_grant(&url, &grant, &host.key()).expect("seal");
    assert!(!blob.contains(&travelled), "the refresh token is sealed");

    let renewed = host
        .open(&blob)
        .expect("open")
        .renew()
        .await
        .expect("renew");
    let Credential::OAuth(renewed_grant) = &renewed.credential else {
        panic!("a browser sign-in");
    };
    assert_ne!(
        renewed_grant.access_token, tokens.access_token,
        "fresh tokens"
    );
    let (_session, client) = JmapSession::connect_with_token(&url, &renewed_grant.access_token)
        .await
        .expect("JMAP session on the host");
    assert!(
        !mailbox::fetch_all(&client)
            .await
            .expect("mailboxes")
            .is_empty()
    );

    // Stalwart issues a new refresh token here but still accepts the one
    // that travelled, so the renewal doesn't retire it: the blob's
    // encryption to a key that dies with the import is what protects it.
}

#[tokio::test]
#[ignore = "drives Stalwart's own sign-in page: just test-stalwart runs it"]
async fn denied_consent_ends_the_flow() {
    let sign_in = StalwartSignIn::from_env(Consent::Deny).await;
    let url = session_url();

    let flow = OAuthFlow::discover_and_register(&url, &app_info(&sign_in), SIGN_IN_SCOPES)
        .await
        .expect("discover and register");

    let started = Instant::now();
    let result = flow.authorize(&sign_in).await;
    let Err(OAuthError::Authorization { error, .. }) = result else {
        panic!("expected the server's error on the redirect, got {result:?}");
    };
    assert_eq!(error, "access_denied");
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "the error should end the flow, not its timeout"
    );
}

fn app_info(sign_in: &StalwartSignIn) -> AppInfo {
    AppInfo {
        client_name: "Neverlight Mail (integration test)".into(),
        client_uri: "https://neverlight.com".into(),
        software_id: "com.neverlight.email".into(),
        software_version: env!("CARGO_PKG_VERSION").into(),
        redirect_uri: sign_in.redirect_uri(),
    }
}

/// What the user answers on the consent screen.
#[derive(Clone, Copy)]
enum Consent {
    Allow,
    Deny,
}

/// Stands in for the browser: signs in on Stalwart's page through its API,
/// answers the consent screen, and follows the redirect to the real loopback
/// listener, as the browser would.
struct StalwartSignIn {
    redirect: LocalServerRedirect,
    user: String,
    password: String,
    consent: Consent,
}

impl StalwartSignIn {
    async fn from_env(consent: Consent) -> Self {
        let user = std::env::var("NEVERLIGHT_MAIL_USER").expect("NEVERLIGHT_MAIL_USER");
        let password =
            std::env::var("NEVERLIGHT_MAIL_JMAP_TOKEN").expect("NEVERLIGHT_MAIL_JMAP_TOKEN");
        let redirect = LocalServerRedirect::bind("Neverlight Mail (integration test)")
            .await
            .expect("bind the redirect listener");
        Self {
            redirect,
            user,
            password,
            consent,
        }
    }
}

impl OAuthRedirectHandler for StalwartSignIn {
    fn redirect_uri(&self) -> String {
        self.redirect.redirect_uri()
    }

    fn open_browser(&self, url: &str) -> Result<(), OAuthError> {
        let (url, user, password, consent) = (
            url.to_string(),
            self.user.clone(),
            self.password.clone(),
            self.consent,
        );
        let redirect_uri = self.redirect.redirect_uri();
        tokio::spawn(async move {
            // A failed sign-in still reaches the listener, as an error, so
            // the flow ends with it instead of waiting out its timeout.
            let callback = match stalwart_sign_in(&url, &user, &password, consent).await {
                Ok(location) => location,
                Err(why) => error_callback(&redirect_uri, &url, &why),
            };
            let delivered = match http_client_builder().build() {
                Ok(http) => http.get(&callback).send().await.map(drop),
                Err(e) => Err(e),
            };
            if let Err(e) = delivered {
                eprintln!("Couldn't deliver the redirect to the listener: {e}");
            }
        });
        Ok(())
    }

    async fn wait_for_redirect(&self, state: &str) -> Result<Redirect, OAuthError> {
        self.redirect.wait_for_redirect(state).await
    }
}

/// Sign in and answer consent through `/api/auth`; returns where the server
/// sends the browser next (the redirect URI with a code, or an error).
async fn stalwart_sign_in(
    auth_url: &str,
    user: &str,
    password: &str,
    consent: Consent,
) -> Result<String, String> {
    let url = reqwest::Url::parse(auth_url).map_err(|e| format!("auth URL: {e}"))?;
    let query = url.query().ok_or("auth URL has no query")?.to_string();
    let api = url.join("/api/auth").map_err(|e| format!("api URL: {e}"))?;
    let http = http_client_builder()
        .build()
        .map_err(|e| format!("HTTP client: {e}"))?;

    let first = post_auth(
        &http,
        &api,
        serde_json::json!({
            "type": "authCode",
            "accountName": user,
            "accountSecret": password,
            "query": query,
        }),
    )
    .await?;
    let reply = match first["type"].as_str() {
        Some("consentRequired") => {
            let token = first["token"]
                .as_str()
                .ok_or("consentRequired without a token")?;
            post_auth(
                &http,
                &api,
                serde_json::json!({
                    "type": "authConsent",
                    "token": token,
                    "query": query,
                    "consent": matches!(consent, Consent::Allow),
                }),
            )
            .await?
        }
        _ => first,
    };
    match reply["type"].as_str() {
        Some("authenticated" | "redirect") => reply["location"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| format!("no location in {reply}")),
        other => Err(format!("sign-in answered {other:?}: {reply}")),
    }
}

async fn post_auth(
    http: &reqwest::Client,
    api: &reqwest::Url,
    body: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let resp = http
        .post(api.clone())
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("POST {api}: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("POST {api}: HTTP {status}: {text}"));
    }
    resp.json().await.map_err(|e| format!("POST {api}: {e}"))
}

/// An error redirect for this sign-in: it carries the auth URL's `state`,
/// or the listener would ignore it.
fn error_callback(redirect_uri: &str, auth_url: &str, why: &str) -> String {
    let (Ok(mut url), Ok(auth)) = (
        reqwest::Url::parse(redirect_uri),
        reqwest::Url::parse(auth_url),
    ) else {
        return redirect_uri.to_string();
    };
    let state = auth
        .query_pairs()
        .find(|(k, _)| k == "state")
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default();
    url.query_pairs_mut()
        .append_pair("error", "test_sign_in_failed")
        .append_pair("error_description", why)
        .append_pair("state", &state);
    url.to_string()
}
