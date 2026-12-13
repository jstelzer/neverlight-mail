//! Discovery and registration end to end, against the recording server:
//! what -08 asks of each step, and that a server breaking it stops the
//! sign-in before anything is sent where it shouldn't be.

use super::*;
use crate::test_server::{TestServer, conforming_metadata, json, redirect};
use crate::types::{OAuthMetadata, ScopeRequest};

const MAIL: &str = "urn:ietf:params:oauth:scope:mail";

fn app() -> AppInfo {
    AppInfo {
        client_name: "test".into(),
        client_uri: "https://example.com".into(),
        software_id: "test".into(),
        software_version: "0".into(),
        redirect_uri: "http://127.0.0.1:49152/callback".into(),
    }
}

/// A 401 naming the resource metadata, as Fastmail answers.
fn challenge() -> String {
    "HTTP/1.1 401 Unauthorized\r\n\
     WWW-Authenticate: Bearer resource_metadata=\"{base}/.well-known/oauth-protected-resource/jmap\"\r\n\
     Content-Length: 0\r\nConnection: close\r\n\r\n"
        .into()
}

fn resource_metadata() -> String {
    json(r#"{"resource":"{base}/jmap","authorization_servers":["{base}"]}"#)
}

fn as_metadata(edit: impl FnOnce(&mut OAuthMetadata)) -> String {
    let mut md = conforming_metadata("{base}");
    edit(&mut md);
    json(&serde_json::to_string(&md).expect("json"))
}

fn not_found() -> String {
    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
}

fn registered(body: &str) -> String {
    json(body).replacen("200 OK", "201 Created", 1)
}

async fn sign_in(server: &TestServer) -> Result<OAuthFlow, OAuthError> {
    sign_in_asking(server, "").await
}

async fn sign_in_asking(server: &TestServer, optional: &str) -> Result<OAuthFlow, OAuthError> {
    let scope = ScopeRequest {
        required: MAIL,
        optional,
    };
    OAuthFlow::discover_and_register(&format!("{}/jmap", server.base), &app(), scope).await
}

const MASKED: &str = "urn:ietf:params:jmap:core https://www.fastmail.com/dev/maskedemail";

/// #176: the optional scopes are registered and asked for with the
/// required one.
#[tokio::test]
async fn optional_scopes_are_asked_for_too() {
    let server = TestServer::start(vec![
        challenge(),
        resource_metadata(),
        as_metadata(|_| {}),
        registered(r#"{"client_id":"c1"}"#),
    ])
    .await;

    let flow = sign_in_asking(&server, MASKED).await.expect("sign in");
    let registration: serde_json::Value = serde_json::from_str(&server.seen()[3].1).expect("json");
    assert_eq!(registration["scope"], format!("{MAIL} {MASKED}"));
    assert_eq!(flow.optional_scope(), MASKED);
    assert!(flow.authorization_url().contains("maskedemail"));
}

/// #176: Fastmail refuses some scope combinations at registration
/// (`invalid_client_metadata`); the sign-in registers again for mail only.
#[tokio::test]
async fn a_refused_registration_is_tried_again_without_the_optional_scopes() {
    let refused =
        json(r#"{"error":"invalid_client_metadata"}"#).replacen("200 OK", "400 Bad Request", 1);
    let server = TestServer::start(vec![
        challenge(),
        resource_metadata(),
        as_metadata(|_| {}),
        refused,
        registered(r#"{"client_id":"c2"}"#),
    ])
    .await;

    let flow = sign_in_asking(&server, MASKED).await.expect("sign in");
    assert_eq!(flow.client_id(), "c2");
    assert_eq!(flow.optional_scope(), "");
    let again: serde_json::Value = serde_json::from_str(&server.seen()[4].1).expect("json");
    assert_eq!(again["scope"], MAIL);
    assert!(!flow.authorization_url().contains("maskedemail"));
}

/// Without optional scopes, a refused registration is the end.
#[tokio::test]
async fn a_refused_registration_for_mail_alone_fails() {
    let refused =
        json(r#"{"error":"invalid_client_metadata"}"#).replacen("200 OK", "400 Bad Request", 1);
    let server = TestServer::start(vec![
        challenge(),
        resource_metadata(),
        as_metadata(|_| {}),
        refused,
    ])
    .await;
    let err = refusal(&server).await;
    assert!(err.contains("invalid_client_metadata"), "{err}");
    assert_eq!(server.seen().len(), 4, "registered once");
}

/// A registration that keeps only some optional scopes (§4.4: its scope
/// wins) asks for only those.
#[tokio::test]
async fn optional_scopes_the_server_didnt_register_are_dropped() {
    let server = TestServer::start(vec![
        challenge(),
        resource_metadata(),
        as_metadata(|_| {}),
        registered(&format!(
            r#"{{"client_id":"c1","scope":"{MAIL} urn:ietf:params:jmap:core"}}"#
        )),
    ])
    .await;

    let flow = sign_in_asking(&server, MASKED).await.expect("sign in");
    assert_eq!(flow.optional_scope(), "urn:ietf:params:jmap:core");
}

/// The error a sign-in that must fail stops with. (`OAuthFlow` isn't
/// `Debug`: it holds the PKCE verifier.)
async fn refusal(server: &TestServer) -> String {
    match sign_in(server).await {
        Ok(_) => panic!("the sign-in should have stopped"),
        Err(e) => e.to_string(),
    }
}

fn paths(server: &TestServer) -> Vec<String> {
    server
        .seen()
        .into_iter()
        .map(|(request, _)| request)
        .collect()
}

#[tokio::test]
async fn a_conforming_server_signs_in() {
    let server = TestServer::start(vec![
        challenge(),
        resource_metadata(),
        as_metadata(|md| md.scopes_supported.push("offline_access".into())),
        registered(r#"{"client_id":"c1"}"#),
    ])
    .await;

    let flow = sign_in(&server).await.expect("sign in");
    assert_eq!(flow.client_id(), "c1");
    assert_eq!(
        flow.resource(),
        server.base,
        "the protected_resources entry"
    );

    let seen = server.seen();
    assert_eq!(
        paths(&server)[..3],
        [
            "GET /jmap",
            "GET /.well-known/oauth-protected-resource/jmap",
            "GET /.well-known/oauth-authorization-server",
        ]
    );
    let registration: serde_json::Value = serde_json::from_str(&seen[3].1).expect("json");
    assert_eq!(
        registration["redirect_uris"],
        serde_json::json!(["http://127.0.0.1/callback"]),
        "the loopback URI is registered without its port (§4.2)"
    );
    assert_eq!(registration["scope"], format!("{MAIL} offline_access"));
    assert_eq!(registration["token_endpoint_auth_method"], "none");

    let url = flow.authorization_url();
    assert!(
        url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A49152%2Fcallback"),
        "the authorization request carries the port (§5.1): {url}"
    );
    assert!(url.contains("scope=urn%3Aietf%3Aparams%3Aoauth%3Ascope%3Amail%20offline_access"));
    assert!(url.ends_with("&prompt=consent"), "{url}");
}

#[tokio::test]
async fn without_rfc_8414_metadata_openid_connect_discovery_is_tried() {
    let server = TestServer::start(vec![
        challenge(),
        resource_metadata(),
        not_found(),
        as_metadata(|_| {}),
        registered(r#"{"client_id":"c1"}"#),
    ])
    .await;

    sign_in(&server).await.expect("sign in");
    assert_eq!(paths(&server)[3], "GET /.well-known/openid-configuration");
}

#[tokio::test]
async fn metadata_that_isnt_json_or_is_redirected_counts_as_missing() {
    let html = as_metadata(|_| {}).replace("application/json", "text/html");
    let moved = redirect(302, "{base}/elsewhere");
    let server = TestServer::start(vec![challenge(), resource_metadata(), html, moved]).await;

    let err = refusal(&server).await;
    assert!(err.contains("not application/json"), "{err}");
    assert!(err.contains("HTTP 302"), "{err}");
    assert_eq!(server.seen().len(), 4, "the redirect isn't followed");
}

#[tokio::test]
async fn nonconforming_metadata_stops_before_registering() {
    let server = TestServer::start(vec![
        challenge(),
        resource_metadata(),
        as_metadata(|md| md.code_challenge_methods_supported = vec!["plain".into()]),
    ])
    .await;

    let err = refusal(&server).await;
    assert!(
        err.contains("code_challenge_methods_supported lacks S256"),
        "{err}"
    );
    assert_eq!(
        server.seen().len(),
        3,
        "no OpenID fallback, no registration"
    );
}

#[tokio::test]
async fn resource_metadata_without_a_resource_isnt_used() {
    let server = TestServer::start(vec![
        challenge(),
        json(r#"{"authorization_servers":["{base}"]}"#),
    ])
    .await;

    let err = refusal(&server).await;
    assert!(err.contains("Missing resource"), "{err}");
}

#[tokio::test]
async fn a_session_url_the_server_doesnt_protect_gets_no_token() {
    let server = TestServer::start(vec![
        challenge(),
        resource_metadata(),
        as_metadata(|md| md.protected_resources = Some(vec!["https://elsewhere.example".into()])),
    ])
    .await;

    let err = refusal(&server).await;
    assert!(err.contains("protected_resources"), "{err}");
    assert_eq!(server.seen().len(), 3, "nothing registered");
}

#[tokio::test]
async fn a_registration_without_the_redirect_uri_or_the_scope_stops() {
    for (body, why) in [
        (
            r#"{"client_id":"c1","redirect_uris":["http://127.0.0.1/other"]}"#,
            "redirect URI",
        ),
        (r#"{"client_id":"c1","scope":"openid"}"#, MAIL),
    ] {
        let server = TestServer::start(vec![
            challenge(),
            resource_metadata(),
            as_metadata(|_| {}),
            registered(body),
        ])
        .await;
        let err = refusal(&server).await;
        assert!(err.contains(why), "{why}: {err}");
    }
}

#[tokio::test]
async fn a_registered_scope_without_offline_access_isnt_asked_for() {
    let server = TestServer::start(vec![
        challenge(),
        resource_metadata(),
        as_metadata(|md| md.scopes_supported.push("offline_access".into())),
        registered(&format!(r#"{{"client_id":"c1","scope":"{MAIL}"}}"#)),
    ])
    .await;

    let url = sign_in(&server).await.expect("sign in").authorization_url();
    assert!(!url.contains("offline_access"), "{url}");
    assert!(!url.contains("prompt="), "{url}");
}
