//! What `call` sends again after a failure (#16): a read whenever its
//! connection fails, a write only when the server said it didn't process it.

use serde_json::json;

use crate::engine::error::Recovery;
use crate::fake_jmap::{FakeJmap, Fault};

fn submitted() -> serde_json::Value {
    json!({ "created": { "send": { "id": "S1" } } })
}

#[tokio::test]
async fn a_submission_whose_reply_was_lost_is_not_sent_again() {
    let fake = FakeJmap::start().await;
    fake.on("EmailSubmission/set", |_| submitted())
        .fail("EmailSubmission/set", Fault::Drop);
    let client = fake.client();
    let call = client.method("EmailSubmission/set", json!({ "create": {} }), "s");

    let err = client.call(vec![call]).await.expect_err("outcome unknown");
    assert_eq!(fake.methods(), ["EmailSubmission/set"], "sent once");
    assert_eq!(err.recovery(), Recovery::Reconnect, "{err}");
}

#[tokio::test]
async fn a_request_with_any_write_in_it_is_not_sent_again() {
    let fake = FakeJmap::start().await;
    fake.on("Email/get", |_| json!({ "list": [] }))
        .on("Email/set", |_| json!({ "updated": { "M1": null } }))
        .fail("Email/get", Fault::Drop);
    let client = fake.client();
    let calls = vec![
        client.method("Email/get", json!({ "ids": ["M1"] }), "g"),
        client.method("Email/set", json!({ "update": { "M1": {} } }), "u"),
    ];

    client.call(calls).await.expect_err("outcome unknown");
    assert_eq!(fake.methods(), ["Email/get", "Email/set"], "sent once");
}

#[tokio::test]
async fn a_read_whose_reply_was_lost_is_sent_again() {
    let fake = FakeJmap::start().await;
    fake.on("Email/query", |_| json!({ "ids": [] }))
        .fail("Email/query", Fault::Drop);
    let client = fake.client();
    let call = client.method("Email/query", json!({}), "q");

    client
        .call(vec![call])
        .await
        .expect("the second try answers");
    assert_eq!(fake.methods(), ["Email/query", "Email/query"]);
}

#[tokio::test]
async fn a_write_the_server_was_too_busy_for_is_sent_again() {
    let fake = FakeJmap::start().await;
    fake.on("EmailSubmission/set", |_| submitted()).fail(
        "EmailSubmission/set",
        Fault::Status {
            status: 503,
            retry_after: Some(0),
        },
    );
    let client = fake.client();
    let call = client.method("EmailSubmission/set", json!({ "create": {} }), "s");

    client.call(vec![call]).await.expect("sent after the 503");
    assert_eq!(fake.methods().len(), 2, "a 503 means it wasn't processed");
}
