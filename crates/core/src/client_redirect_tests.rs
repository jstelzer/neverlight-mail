//! Redirects (#16): followed within the origin, never out of it, at connect
//! or on any call. The token, and the request with the mail in it, go only
//! where the server's session points.

use serde_json::json;

use crate::engine::error::{ConnectError, JmapError, Recovery};
use crate::engine::session::JmapSession;
use crate::fake_jmap::{FakeJmap, Fault};
use crate::test_http::{self, Step};

fn redirect(status: u16, to: String) -> Fault {
    Fault::Redirect { status, to }
}

#[tokio::test]
async fn a_call_redirected_to_another_site_isnt_sent_there() {
    // 302 turns the POST into a GET; 307 and 308 send the body again.
    for status in [302, 307, 308] {
        let (fake, elsewhere) = (FakeJmap::start().await, FakeJmap::start().await);
        elsewhere.on("Email/set", |_| json!({ "updated": { "M1": null } }));
        fake.fail(
            "Email/set",
            redirect(status, format!("{}/api", elsewhere.base())),
        );
        let client = fake.client();
        let call = client.method(
            "Email/set",
            json!({ "update": { "M1": { "keywords/$seen": true } } }),
            "u",
        );

        let err = client.call(vec![call]).await.expect_err("not followed");
        assert!(
            matches!(err, JmapError::Redirected { status: s } if s == status),
            "{status}: {err}"
        );
        assert_eq!(err.recovery(), Recovery::Reconnect, "{status}");
        assert!(
            elsewhere.requests().is_empty(),
            "{status}: nothing sent there"
        );
    }
}

#[tokio::test]
async fn a_redirect_within_the_server_is_followed_with_the_credential() {
    let fake = FakeJmap::start().await;
    fake.on("Email/query", |_| json!({ "ids": ["M1"] })).fail(
        "Email/query",
        redirect(307, format!("{}/api/v2", fake.base())),
    );
    let client = fake.client();
    let call = client.method("Email/query", json!({}), "q");

    client.call(vec![call]).await.expect("followed");
    let seen = fake.requests();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[1].path, "/api/v2");
    assert_eq!(seen[1].method, "POST", "a 307 keeps the method and body");
    assert!(seen[1].authorized, "the same origin keeps the credential");
}

#[tokio::test]
async fn a_session_redirected_to_another_site_isnt_trusted() {
    let elsewhere = FakeJmap::start().await;
    let session_url = test_http::serve_once(vec![Step::text(&format!(
        "HTTP/1.1 302 Found\r\nLocation: {}/session?ticket=secret\r\n\
         Content-Length: 0\r\nConnection: close\r\n\r\n",
        elsewhere.base()
    ))])
    .await;

    let Err(err) =
        JmapSession::connect_with_token(&format!("{session_url}/session"), "fmu1-t").await
    else {
        panic!("connected through a redirect to another site");
    };
    let ConnectError::Redirected { to } = &err else {
        panic!("{err}");
    };
    assert_eq!(to, elsewhere.base(), "the origin only, no path or query");
    assert_eq!(err.recovery(), Recovery::RetryLater);
    assert!(elsewhere.requests().is_empty(), "nothing sent there");
}
