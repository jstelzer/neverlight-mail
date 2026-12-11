//! Integration tests: flag operations, move/trash, mailbox CRUD.

use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::email::JunkTraining;
use neverlight_mail_core::error::{ConnectError, JmapError, Recovery, SetErrorKind};
use neverlight_mail_core::session::JmapSession;
use neverlight_mail_core::types::FlagOp;
use neverlight_mail_core::{email, mailbox};
use neverlight_mail_test_support::{connect_client, session_url, skip_if_no_env};
use serde_json::json;

#[tokio::test]
async fn a_wrong_token_is_a_rejected_credential() {
    skip_if_no_env!();
    let err = JmapSession::connect_with_token(&session_url(), "not-a-token")
        .await
        .expect_err("a made-up token is refused");
    assert!(matches!(err, ConnectError::Rejected { .. }), "{err}");
    assert_eq!(err.recovery(), Recovery::NeedsCredentials);
}

#[tokio::test]
async fn updating_a_missing_email_is_not_found() {
    skip_if_no_env!();
    let (_session, client) = connect_client().await;
    let err = email::set_flag(&client, "Mdoesnotexist", &FlagOp::SetSeen(true))
        .await
        .expect_err("there is no such email");
    assert!(
        matches!(
            err,
            JmapError::SetFailed {
                kind: SetErrorKind::NotFound,
                ..
            }
        ),
        "{err}"
    );
}

#[tokio::test]
async fn toggle_read_flag() {
    skip_if_no_env!();
    let (_session, client) = connect_client().await;

    let folders = mailbox::fetch_all(&client).await.expect("fetch_all");
    let inbox_id = mailbox::find_by_role(&folders, "inbox").expect("no inbox");

    let (messages, _) = email::query_and_get(&client, &inbox_id, 5, 0)
        .await
        .expect("query_and_get");

    let Some(msg) = messages.first() else {
        eprintln!("SKIP: inbox is empty");
        return;
    };

    let original_read = msg.is_read;
    let email_id = &msg.email_id;

    email::set_flag(&client, email_id, &FlagOp::SetSeen(!original_read))
        .await
        .expect("set_flag failed");

    let updated = email::get_summaries(&client, std::slice::from_ref(email_id), &inbox_id)
        .await
        .expect("get_summaries");
    assert_eq!(
        updated[0].is_read, !original_read,
        "flag should have toggled"
    );

    email::set_flag(&client, email_id, &FlagOp::SetSeen(original_read))
        .await
        .expect("restore flag failed");

    eprintln!(
        "Toggled read flag on '{}': {} → {} → {} (restored)",
        msg.subject, original_read, !original_read, original_read
    );
}

#[tokio::test]
async fn move_message_to_trash_and_back() {
    skip_if_no_env!();
    let (_session, client) = connect_client().await;

    let folders = mailbox::fetch_all(&client).await.expect("fetch_all");
    let inbox_id = mailbox::find_by_role(&folders, "inbox").expect("no inbox");
    let trash_id = mailbox::find_by_role(&folders, "trash").expect("no trash");

    let (messages, _) = email::query_and_get(&client, &inbox_id, 5, 0)
        .await
        .expect("query_and_get");

    let Some(msg) = messages.first() else {
        eprintln!("SKIP: inbox is empty");
        return;
    };
    let email_id = &msg.email_id;

    email::trash(&client, email_id, &inbox_id, &trash_id)
        .await
        .expect("trash failed");

    let in_trash = email::get_summaries(&client, std::slice::from_ref(email_id), &trash_id)
        .await
        .expect("get from trash");
    assert_eq!(in_trash.len(), 1, "message should be in trash");

    email::move_to(&client, email_id, &trash_id, &inbox_id)
        .await
        .expect("move back failed");

    let in_inbox = email::get_summaries(&client, std::slice::from_ref(email_id), &inbox_id)
        .await
        .expect("get from inbox");
    assert_eq!(in_inbox.len(), 1, "message should be back in inbox");

    eprintln!("Moved '{}' to trash and back: {}", msg.subject, email_id);
}

/// The email's keywords on the server.
async fn keywords(client: &JmapClient, email_id: &str) -> serde_json::Value {
    let call = client.method(
        "Email/get",
        json!({ "ids": [email_id], "properties": ["keywords"] }),
        "g",
    );
    let resp = client.call(vec![call]).await.expect("Email/get");
    resp.method_responses[0].1["list"][0]["keywords"].clone()
}

/// A move into Junk sets `$junk`, and back out sets `$notjunk` (#104). On a
/// message the test creates, so no real mail trains the filter.
#[tokio::test]
async fn moving_into_and_out_of_junk_trains_the_filter() {
    skip_if_no_env!();
    let (_session, client) = connect_client().await;
    let folders = mailbox::fetch_all(&client).await.expect("fetch_all");
    let inbox_id = mailbox::find_by_role(&folders, "inbox").expect("no inbox");
    let Some(junk_id) = mailbox::find_by_role(&folders, "junk") else {
        eprintln!("SKIP: no junk-role mailbox");
        return;
    };
    let resp = client
        .call(vec![client.method(
            "Email/set",
            json!({
                "create": { "j": {
                    "mailboxIds": { &inbox_id: true },
                    "keywords": { "$seen": true },
                    "from": [{ "email": "carol@neverlight.test" }],
                    "subject": "[neverlight test] junk training",
                    "bodyValues": { "b": { "value": "Not really spam" } },
                    "textBody": [{ "partId": "b", "type": "text/plain" }],
                }},
            }),
            "c",
        )])
        .await
        .expect("create");
    let email_id = resp.method_responses[0].1["created"]["j"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("not created: {}", resp.method_responses[0].1))
        .to_owned();
    let ids = std::slice::from_ref(&email_id);

    let junk = JunkTraining::for_move(&folders, &inbox_id, &junk_id);
    assert_eq!(junk, JunkTraining::MarkJunk);
    email::move_batch(&client, ids, &inbox_id, &junk_id, junk)
        .await
        .expect("move to junk");
    let kw = keywords(&client, &email_id).await;
    assert_eq!(kw["$junk"], true, "{kw}");
    assert!(kw.get("$notjunk").is_none(), "{kw}");

    let not_junk = JunkTraining::for_move(&folders, &junk_id, &inbox_id);
    email::move_batch(&client, ids, &junk_id, &inbox_id, not_junk)
        .await
        .expect("move back");
    let kw = keywords(&client, &email_id).await;
    assert_eq!(kw["$notjunk"], true, "{kw}");
    assert!(kw.get("$junk").is_none(), "{kw}");

    email::destroy(&client, ids).await.expect("destroy");
}

#[tokio::test]
async fn create_rename_delete_mailbox() {
    skip_if_no_env!();
    let (_session, client) = connect_client().await;

    let mailbox_id = mailbox::create(&client, "neverlight-test-folder", None)
        .await
        .expect("create mailbox failed");
    assert!(!mailbox_id.is_empty());
    eprintln!("Created mailbox: {mailbox_id}");

    let folders = mailbox::fetch_all(&client).await.expect("fetch_all");
    let found = folders.iter().find(|f| f.mailbox_id == mailbox_id);
    assert!(found.is_some(), "new mailbox should appear in list");
    assert_eq!(found.unwrap().name, "neverlight-test-folder");

    mailbox::rename(&client, &mailbox_id, "neverlight-test-renamed")
        .await
        .expect("rename failed");

    let folders = mailbox::fetch_all(&client)
        .await
        .expect("fetch_all after rename");
    let found = folders.iter().find(|f| f.mailbox_id == mailbox_id).unwrap();
    assert_eq!(found.name, "neverlight-test-renamed");
    eprintln!("Renamed to: {}", found.name);

    mailbox::destroy(&client, &mailbox_id, false)
        .await
        .expect("destroy failed");

    let folders = mailbox::fetch_all(&client)
        .await
        .expect("fetch_all after destroy");
    let found = folders.iter().find(|f| f.mailbox_id == mailbox_id);
    assert!(found.is_none(), "deleted mailbox should not appear in list");
    eprintln!("Deleted mailbox {mailbox_id}");
}
