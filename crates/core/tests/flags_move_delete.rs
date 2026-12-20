//! Integration tests: flag operations, move/trash, mailbox CRUD.

use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::email::JunkTraining;
use neverlight_mail_core::error::{ConnectError, JmapError, Recovery, SetErrorKind};
use neverlight_mail_core::models::Folder;
use neverlight_mail_core::rights::{self, Right};
use neverlight_mail_core::session::JmapSession;
use neverlight_mail_core::types::FlagOp;
use neverlight_mail_core::{email, folders, mailbox};
use neverlight_mail_test_support::{connect_as, connect_client, session_url};
use serde_json::json;

#[tokio::test]
async fn a_wrong_token_is_a_rejected_credential() {
    let err = JmapSession::connect_with_token(&session_url(), "not-a-token")
        .await
        .expect_err("a made-up token is refused");
    assert!(matches!(err, ConnectError::Rejected { .. }), "{err}");
    assert_eq!(err.recovery(), Recovery::NeedsCredentials);
}

#[tokio::test]
async fn updating_a_missing_email_is_not_found() {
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
    let (_session, client) = connect_client().await;

    let folders = mailbox::fetch_all(&client).await.expect("fetch_all");
    let inbox_id = mailbox::find_by_role(&folders, "inbox").expect("no inbox");

    let (messages, _) = email::query_and_get(&client, &inbox_id, 5, 0)
        .await
        .expect("query_and_get");

    let Some(msg) = messages.first() else {
        panic!("the inbox is empty: these suites need mail in it");
    };

    let original_read = msg.is_read;
    let email_id = &msg.email_id;

    email::set_flag(&client, email_id, &FlagOp::SetSeen(!original_read))
        .await
        .expect("set_flag failed");

    let updated = email::get_summaries(&client, std::slice::from_ref(email_id))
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
    let (_session, client) = connect_client().await;

    let folders = mailbox::fetch_all(&client).await.expect("fetch_all");
    let inbox_id = mailbox::find_by_role(&folders, "inbox").expect("no inbox");
    let trash_id = mailbox::find_by_role(&folders, "trash").expect("no trash");

    let (messages, _) = email::query_and_get(&client, &inbox_id, 5, 0)
        .await
        .expect("query_and_get");

    let Some(msg) = messages.first() else {
        panic!("the inbox is empty: these suites need mail in it");
    };
    let email_id = &msg.email_id;

    email::trash(&client, email_id, &inbox_id, &trash_id)
        .await
        .expect("trash failed");

    let in_trash = email::get_summaries(&client, std::slice::from_ref(email_id))
        .await
        .expect("get from trash");
    assert_eq!(in_trash.len(), 1, "message should be in trash");

    email::move_to(&client, email_id, &trash_id, &inbox_id)
        .await
        .expect("move back failed");

    let in_inbox = email::get_summaries(&client, std::slice::from_ref(email_id))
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
    let (_session, client) = connect_client().await;
    let folders = mailbox::fetch_all(&client).await.expect("fetch_all");
    let inbox_id = mailbox::find_by_role(&folders, "inbox").expect("no inbox");
    let Some(junk_id) = mailbox::find_by_role(&folders, "junk") else {
        panic!("no junk-role mailbox: leave this test out where the server has none");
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

/// Deleting a folder with mail in it (#331): mail that's only there goes to
/// Trash, mail that's in the Inbox too stays in the Inbox, and the server
/// refuses to destroy a folder that still has mail, so none is lost.
#[tokio::test]
async fn deleting_a_folder_moves_its_mail_to_trash() {
    let (_session, client) = connect_client().await;
    let list = mailbox::fetch_all(&client).await.expect("fetch_all");
    let inbox = mailbox::find_by_role(&list, "inbox").expect("no inbox");
    let trash = mailbox::find_by_role(&list, "trash").expect("no trash");
    let parent = folders::create(&client, "neverlight-test-parent", None)
        .await
        .expect("create the parent");
    let child = folders::create(&client, "neverlight-test-child", Some(&parent))
        .await
        .expect("create the child");

    let mail = |subject: &str| {
        json!({
            "mailboxIds": { &child: true },
            "keywords": { "$seen": true },
            "from": [{ "email": "carol@neverlight.test" }],
            "subject": subject,
            "bodyValues": { "b": { "value": "In a folder to delete" } },
            "textBody": [{ "partId": "b", "type": "text/plain" }],
        })
    };
    let resp = client
        .call(vec![client.method(
            "Email/set",
            json!({ "create": {
                "only": mail("[neverlight test] only here"),
                "both": mail("[neverlight test] here too"),
            }}),
            "c",
        )])
        .await
        .expect("create mail");
    let created = &resp.method_responses[0].1["created"];
    let id = |key: &str| {
        created[key]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("not created: {}", resp.method_responses[0].1))
            .to_owned()
    };
    let (only, both) = (id("only"), id("both"));
    // Not created in both: James takes one mailbox for a new email.
    let add_inbox = json!({ "update": { &both: { format!("mailboxIds/{inbox}"): true } } });
    let resp = client
        .call(vec![client.method("Email/set", add_inbox, "u")])
        .await
        .expect("add to the inbox");
    let set = &resp.method_responses[0].1;
    assert!(set["updated"].get(&both).is_some(), "{set}");

    let err = mailbox::destroy(&client, &child, false)
        .await
        .expect_err("it has mail");
    assert!(
        matches!(
            err,
            JmapError::SetFailed {
                kind: SetErrorKind::MailboxHasEmail,
                ..
            }
        ),
        "{err}"
    );
    let err = folders::delete(&client, &parent)
        .await
        .expect_err("it has a subfolder");
    assert!(matches!(err, JmapError::Folder(_)), "{err}");

    folders::delete(&client, &child)
        .await
        .expect("delete the child");
    folders::delete(&client, &parent)
        .await
        .expect("delete the empty parent");

    let after = mailbox::fetch_all(&client).await.expect("fetch_all");
    assert!(
        !after
            .iter()
            .any(|f| f.mailbox_id == child || f.mailbox_id == parent),
        "both folders are gone"
    );
    let ids = [only.clone(), both.clone()];
    let left = email::get_summaries(&client, &ids).await.expect("get mail");
    let mailboxes = |id: &str| {
        left.iter()
            .find(|m| m.email_id == id)
            .unwrap_or_else(|| panic!("{id} was destroyed"))
            .mailbox_ids
            .clone()
    };
    assert_eq!(mailboxes(&only), [trash]);
    assert_eq!(mailboxes(&both), [inbox]);

    email::destroy(&client, &ids).await.expect("clean up");
}

const SHARE: &str = "urn:ietf:params:jmap:mail:share";
const JAMES_SHARES: &str = "urn:apache:james:params:jmap:mail:shares";

/// A mailbox bob shares read-only with alice (#103, #110): alice's
/// `myRights` parse as read-only, the checks the thread actions make refuse
/// a flag change and a move, and the server refuses the change too, so the
/// rights mean what core takes them to mean.
///
/// RFC 9670 servers (Stalwart, Cyrus) share with `shareWith` and show the
/// mailbox in bob's account, which core doesn't open yet; James shares with
/// its own `sharedWith` (IMAP ACL letters) and shows it in alice's account,
/// to a request using its capability. Either way the apps don't show shared
/// mailboxes yet: the test reaches them itself.
#[tokio::test]
#[ignore = "needs a second user: NEVERLIGHT_MAIL_TEST_RECIPIENT and _RECIPIENT_TOKEN; the server recipes run it"]
async fn a_mailbox_shared_read_only_refuses_changes() {
    let (_session, alice) = connect_client().await;
    let bob_user =
        std::env::var("NEVERLIGHT_MAIL_TEST_RECIPIENT").expect("NEVERLIGHT_MAIL_TEST_RECIPIENT");
    let bob_token = std::env::var("NEVERLIGHT_MAIL_TEST_RECIPIENT_TOKEN")
        .expect("NEVERLIGHT_MAIL_TEST_RECIPIENT_TOKEN");
    let (_session, bob) = connect_as(&bob_user, &bob_token).await;
    let alice_user = std::env::var("NEVERLIGHT_MAIL_USER").expect("NEVERLIGHT_MAIL_USER");
    let name = format!(
        "nl-shared-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_millis()
    );

    // Bob makes the mailbox and shares it: read, nothing else. RFC 9670
    // first; a server without it refuses the capability, and James has its
    // own.
    let share = json!({ &alice.account_id: { "mayReadItems": true } });
    let rfc = json!({ "create": { "s": { "name": &name, "shareWith": share } } });
    let (capability, resp) = match bob
        .call_with(&[SHARE], vec![bob.method("Mailbox/set", rfc, "m")])
        .await
    {
        Ok(resp) => (SHARE, resp),
        Err(JmapError::Request { .. }) => {
            let plain = json!({ "create": { "s": { "name": &name } } });
            let resp = bob
                .call_with(&[JAMES_SHARES], vec![bob.method("Mailbox/set", plain, "m")])
                .await
                .expect("the server shares no mailboxes: leave this test out for it");
            (JAMES_SHARES, resp)
        }
        Err(e) => panic!("Mailbox/set: {e}"),
    };
    let shared_id = resp.method_responses[0].1["created"]["s"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("not created: {}", resp.method_responses[0].1))
        .to_owned();
    if capability == JAMES_SHARES {
        let sharing = json!({ "update": { &shared_id: {
            "sharedWith": { &alice_user: ["l", "r"] },
        }}});
        let resp = bob
            .call_with(&[capability], vec![bob.method("Mailbox/set", sharing, "m")])
            .await
            .expect("share");
        assert!(
            resp.method_responses[0].1["updated"]
                .get(&shared_id)
                .is_some(),
            "not shared: {}",
            resp.method_responses[0].1
        );
    }
    let created = bob
        .call(vec![bob.method(
            "Email/set",
            json!({ "create": { "e": {
                "mailboxIds": { &shared_id: true },
                "from": [{ "email": "carol@neverlight.test" }],
                "subject": "[neverlight test] shared read-only",
                "bodyValues": { "b": { "value": "Look, don't touch" } },
                "textBody": [{ "partId": "b", "type": "text/plain" }],
            }}}),
            "c",
        )])
        .await
        .expect("Email/set");
    let email_id = created.method_responses[0].1["created"]["e"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("not created: {}", created.method_responses[0].1))
        .to_owned();

    // Alice finds it where her server shows it: her account, else bob's.
    // James lists a delegated mailbox only to a request using its
    // capability, which core's fetch_all doesn't send.
    let own = if capability == JAMES_SHARES {
        let get = alice.method("Mailbox/get", json!({}), "m");
        let resp = alice
            .call_with(&[JAMES_SHARES], vec![get])
            .await
            .expect("Mailbox/get");
        let list = resp.method_responses[0].1["list"].as_array().cloned();
        mailbox::parse_mailboxes_from_list(&list.unwrap_or_default()).expect("parse")
    } else {
        mailbox::fetch_all(&alice).await.expect("alice's mailboxes")
    };
    let mut view = alice.clone();
    let shared_folders = if own.iter().any(|f| f.name == name) {
        own.clone()
    } else {
        view.account_id = bob.account_id.clone();
        mailbox::fetch_all(&view)
            .await
            .expect("bob's account, as alice")
    };
    let outcome = check_read_only(&view, &own, &shared_folders, &name, &email_id).await;

    let cleanup = bob
        .call(vec![bob.method(
            "Mailbox/set",
            json!({ "destroy": [&shared_id], "onDestroyRemoveEmails": true }),
            "d",
        )])
        .await
        .expect("destroy the shared mailbox");
    assert!(
        cleanup.method_responses[0].1["destroyed"]
            .as_array()
            .is_some_and(|d| d.contains(&json!(shared_id))),
        "not destroyed: {}",
        cleanup.method_responses[0].1
    );
    outcome.unwrap_or_else(|why| panic!("{why}"));
}

/// The checks of `a_mailbox_shared_read_only_refuses_changes`, as alice
/// (`view`): an error says which failed, so the caller can clean up first.
async fn check_read_only(
    view: &JmapClient,
    own: &[Folder],
    shared_folders: &[Folder],
    name: &str,
    email_id: &str,
) -> Result<(), String> {
    let shared = shared_folders
        .iter()
        .find(|f| f.name == name)
        .ok_or_else(|| format!("alice can't see {name}"))?;
    let rights = shared.rights;
    if !rights.may(Right::ReadItems) {
        return Err(format!("alice can't read {name}: {rights:?}"));
    }
    for right in [
        Right::AddItems,
        Right::RemoveItems,
        Right::SetSeen,
        Right::SetKeywords,
    ] {
        if rights.may(right) {
            return Err(format!("alice may {right:?} in {name}: {rights:?}"));
        }
    }
    let all: Vec<Folder> = own.iter().chain(shared_folders).cloned().collect();
    let inbox = mailbox::find_by_role(own, "inbox").ok_or("alice has no inbox")?;
    rights::check_flag(&all, &shared.mailbox_id, FlagOp::SetSeen(true))
        .err()
        .ok_or("check_flag allowed marking read")?;
    rights::check_move(&all, &shared.mailbox_id, &inbox)
        .err()
        .ok_or("check_move allowed moving out")?;
    // The server agrees: changing it anyway is refused (Cyrus and Stalwart
    // say forbidden, James notFound).
    match email::set_flags_batch(view, &[(email_id.to_owned(), FlagOp::SetSeen(true))]).await {
        Err(JmapError::SetFailed { .. }) => Ok(()),
        other => Err(format!("the server let alice mark it read: {other:?}")),
    }
}
