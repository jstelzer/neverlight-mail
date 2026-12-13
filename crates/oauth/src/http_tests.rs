//! Redirects on the requests that carry secrets: followed within the
//! origin, never out of it (#16).

use crate::registration::register_client;
use crate::test_server::{TestServer, conforming_metadata, json, redirect};
use crate::types::{AppInfo, OAuthError, ScopeRequest};
use crate::{exchange_code, refresh_access_token};

const TOKENS: &str =
    r#"{"access_token":"a","token_type":"Bearer","refresh_token":"r","expires_in":60}"#;

/// The token endpoint redirects to another site, which would answer with
/// tokens: nothing is sent there, and the caller learns where it pointed.
#[tokio::test]
async fn a_refresh_redirected_to_another_site_doesnt_send_the_refresh_token_there() {
    for status in [302, 307, 308] {
        let elsewhere = TestServer::start(vec![json(TOKENS)]).await;
        let server = TestServer::start(vec![redirect(
            status,
            &format!("{}/token?x=1", elsewhere.base),
        )])
        .await;

        let err = refresh_access_token(
            &format!("{}/token", server.base),
            "client",
            "the-refresh-token",
            ScopeRequest::required("scope"),
            "resource",
        )
        .await
        .expect_err("not followed");
        let OAuthError::Redirected { to } = &err else {
            panic!("{status}: {err}");
        };
        assert_eq!(to, &elsewhere.base, "{status}: the origin only");
        assert!(elsewhere.seen().is_empty(), "{status}: nothing sent there");
    }
}

#[tokio::test]
async fn a_code_exchange_redirected_to_another_site_doesnt_send_the_code_there() {
    let elsewhere = TestServer::start(vec![json(TOKENS)]).await;
    let server = TestServer::start(vec![redirect(307, &elsewhere.base)]).await;

    let err = exchange_code(
        &format!("{}/token", server.base),
        "client",
        "the-code",
        "http://127.0.0.1/callback",
        "the-verifier",
        "resource",
        ScopeRequest::required("scope"),
    )
    .await
    .expect_err("not followed");
    assert!(matches!(err, OAuthError::Redirected { .. }), "{err}");
    assert!(elsewhere.seen().is_empty());
}

/// Not even within the server: the token endpoint answers, or it's an error.
#[tokio::test]
async fn a_token_endpoint_redirect_within_the_server_isnt_followed_either() {
    let server = TestServer::start(vec![redirect(307, "{base}/v2/token"), json(TOKENS)]).await;

    let err = refresh_access_token(
        &format!("{}/token", server.base),
        "client",
        "the-refresh-token",
        ScopeRequest::required("scope"),
        "resource",
    )
    .await
    .expect_err("not followed");
    assert!(matches!(err, OAuthError::Redirected { .. }), "{err}");
    assert_eq!(server.seen().len(), 1, "the refresh token was sent once");
}

/// Every client from the builder follows a redirect within the origin,
/// keeping the method and body (core's JMAP calls rely on that).
#[tokio::test]
async fn the_builder_follows_redirects_within_the_origin_only() {
    let elsewhere = TestServer::start(vec![json("{}")]).await;
    let server = TestServer::start(vec![
        redirect(307, "{base}/moved"),
        redirect(307, &format!("{}/away", elsewhere.base)),
    ])
    .await;
    let http = crate::http_client_builder().build().expect("client");

    let resp = http
        .post(format!("{}/start", server.base))
        .body("payload")
        .send()
        .await
        .expect("response");
    assert_eq!(resp.status().as_u16(), 307, "the redirect away comes back");
    assert_eq!(crate::redirect_target(&resp), elsewhere.base);
    let seen = server.seen();
    assert_eq!(seen[1], ("POST /moved".into(), "payload".into()));
    assert!(elsewhere.seen().is_empty());
}

#[tokio::test]
async fn a_registration_redirected_to_another_site_isnt_sent_there() {
    let elsewhere = TestServer::start(vec![json(r#"{"client_id":"theirs"}"#)]).await;
    let server = TestServer::start(vec![redirect(307, &elsewhere.base)]).await;
    let metadata = conforming_metadata(&server.base);
    let app = AppInfo {
        client_name: "test".into(),
        client_uri: "https://example.com".into(),
        software_id: "test".into(),
        software_version: "0".into(),
        redirect_uri: "http://127.0.0.1/callback".into(),
    };

    let err = register_client(&metadata, &app, "scope")
        .await
        .expect_err("not followed");
    assert!(matches!(err, OAuthError::Redirected { .. }), "{err}");
    assert!(elsewhere.seen().is_empty());
}
