use super::*;
use crate::engine::capabilities::CapabilityAccounts;
use crate::engine::session::JmapSession;
use crate::fake_jmap::FakeJmap;

/// A fake whose folders are Inbox, Trash, Work with Reports in it, and Old.
fn fake_folders(fake: &FakeJmap) {
    fake.on("Mailbox/get", |_| {
        json!({ "list": [
            { "id": "inbox", "name": "Inbox", "role": "inbox" },
            { "id": "trash", "name": "Trash", "role": "trash" },
            { "id": "work", "name": "Work" },
            { "id": "reports", "name": "Reports", "parentId": "work" },
            { "id": "old", "name": "Old" },
            { "id": "shared", "name": "Shared", "myRights": {
                "mayCreateChild": false, "mayRename": false, "mayDelete": false } },
        ] })
    });
}

/// Old holds e1 (only there), e2 (in the Inbox too) and e3 (gone by the time
/// its mailboxes are read).
fn fake_old_mail(fake: &FakeJmap) {
    fake.on("Email/query", |args| {
        let all = ["e1", "e2", "e3"];
        let from = args["position"].as_u64().unwrap_or(0) as usize;
        // Two to a page, whatever was asked for.
        let page: Vec<_> = all.iter().skip(from).take(2).collect();
        json!({ "ids": page })
    })
    .on("Email/get", |_| {
        json!({ "list": [
            { "id": "e1", "mailboxIds": { "old": true } },
            { "id": "e2", "mailboxIds": { "old": true, "inbox": true } },
        ], "notFound": ["e3"] })
    })
    .on("Email/set", |_| json!({ "updated": {} }));
}

fn refusal(result: Result<impl std::fmt::Debug, JmapError>) -> FolderRefusal {
    match result {
        Err(JmapError::Folder(refusal)) => refusal,
        other => panic!("not a refusal: {other:?}"),
    }
}

#[tokio::test]
async fn creates_with_the_typed_name_trimmed() {
    let fake = FakeJmap::start().await;
    fake_folders(&fake);
    fake.on(
        "Mailbox/set",
        |_| json!({ "created": { "mb": { "id": "new" } } }),
    );

    let id = create(&fake.client(), "  Plans ", Some("work")).await;

    assert_eq!(id.expect("created"), "new");
    let sent = &fake.args("Mailbox/set")[0]["create"]["mb"];
    assert_eq!(sent, &json!({ "name": "Plans", "parentId": "work" }));
}

#[tokio::test]
async fn a_name_is_needed_and_free_among_its_siblings_only() {
    let fake = FakeJmap::start().await;
    fake_folders(&fake);
    fake.on(
        "Mailbox/set",
        |_| json!({ "created": { "mb": { "id": "new" } } }),
    );
    let client = fake.client();

    assert_eq!(
        refusal(create(&client, " ", None).await),
        FolderRefusal::NoName
    );
    let taken = FolderRefusal::NameTaken("Reports".into());
    assert_eq!(
        refusal(create(&client, "Reports", Some("work")).await),
        taken
    );
    assert_eq!(
        refusal(rename(&client, "old", "Work").await),
        FolderRefusal::NameTaken("Work".into())
    );
    assert!(fake.args("Mailbox/set").is_empty(), "nothing was sent");

    create(&client, "Reports", None)
        .await
        .expect("another parent, so it's free");
    rename(&client, "old", "Old").await.expect("its own name");
}

#[tokio::test]
async fn rights_and_roles_refuse_before_sending() {
    let fake = FakeJmap::start().await;
    fake_folders(&fake);
    let client = fake.client();

    for result in [
        create(&client, "New", Some("shared")).await.map(drop),
        rename(&client, "shared", "New").await,
        delete(&client, "shared").await,
    ] {
        // Creating checks the parent's rights directly.
        assert!(
            matches!(
                result,
                Err(JmapError::NotAllowed(_) | JmapError::Folder(FolderRefusal::NotAllowed(_)))
            ),
            "{result:?}"
        );
    }
    let system = FolderRefusal::System("Inbox".into());
    assert_eq!(refusal(rename(&client, "inbox", "In").await), system);
    assert_eq!(refusal(delete(&client, "inbox").await), system);
    assert_eq!(
        refusal(delete(&client, "nowhere").await),
        FolderRefusal::Gone
    );
    assert!(fake.args("Mailbox/set").is_empty());
}

#[tokio::test]
async fn a_top_level_folder_needs_the_accounts_leave() {
    let fake = FakeJmap::start().await;
    fake_folders(&fake);
    let session = JmapSession {
        capability_accounts: CapabilityAccounts {
            top_level_folders: TopLevelFolders::Refused,
            ..CapabilityAccounts::default()
        },
        ..JmapSession::for_test(fake.base())
    };
    let client = crate::test_http::client(fake.base(), session);

    assert_eq!(
        refusal(create(&client, "New", None).await),
        FolderRefusal::TopLevel
    );
}

#[test]
fn only_a_session_that_says_no_refuses_top_level_folders() {
    let session = |mail: Value| {
        json!({ "accounts": { "a": { "accountCapabilities": {
            "urn:ietf:params:jmap:mail": mail } } } })
    };
    let of = |mail| TopLevelFolders::of(&session(mail), "a");
    assert_eq!(
        of(json!({ "mayCreateTopLevelMailbox": false })),
        TopLevelFolders::Refused
    );
    assert_eq!(
        of(json!({ "mayCreateTopLevelMailbox": true })),
        TopLevelFolders::Allowed
    );
    assert_eq!(of(json!({})), TopLevelFolders::Allowed);
}

#[tokio::test]
async fn deleting_moves_mail_that_is_nowhere_else_to_trash_first() {
    let fake = FakeJmap::start().await;
    fake_folders(&fake);
    fake_old_mail(&fake);
    fake.on("Mailbox/set", |_| json!({ "destroyed": ["old"] }));

    delete(&fake.client(), "old").await.expect("deleted");

    assert_eq!(
        fake.args("Email/get")[0]["ids"],
        json!(["e1", "e2", "e3"]),
        "every page was read"
    );
    assert_eq!(
        fake.args("Email/set")[0]["update"],
        json!({
            "e1": { "mailboxIds/old": null, "mailboxIds/trash": true },
            "e2": { "mailboxIds/old": null },
        })
    );
    let destroy = &fake.args("Mailbox/set")[0];
    assert_eq!(destroy["destroy"], json!(["old"]));
    assert_eq!(destroy["onDestroyRemoveEmails"], false);
    let methods = fake.methods();
    assert_eq!(methods.last().map(String::as_str), Some("Mailbox/set"));
}

#[tokio::test]
async fn a_failed_move_leaves_the_folder() {
    let fake = FakeJmap::start().await;
    fake_folders(&fake);
    fake_old_mail(&fake);
    fake.on(
        "Email/set",
        |_| json!({ "notUpdated": { "e1": { "type": "forbidden" } } }),
    );

    let err = delete(&fake.client(), "old").await.expect_err("not moved");

    assert!(matches!(err, JmapError::SetFailed { .. }), "{err}");
    assert!(fake.args("Mailbox/set").is_empty(), "nothing was destroyed");
}

#[tokio::test]
async fn mail_that_arrives_meanwhile_keeps_the_folder() {
    let fake = FakeJmap::start().await;
    fake_folders(&fake);
    fake_old_mail(&fake);
    fake.on(
        "Mailbox/set",
        |_| json!({ "notDestroyed": { "old": { "type": "mailboxHasEmail" } } }),
    );

    assert_eq!(
        refusal(delete(&fake.client(), "old").await),
        FolderRefusal::StillHasMail("Old".into())
    );
}

#[tokio::test]
async fn a_folder_with_subfolders_keeps_its_mail() {
    let fake = FakeJmap::start().await;
    fake_folders(&fake);
    fake_old_mail(&fake);

    assert_eq!(
        refusal(delete(&fake.client(), "work").await),
        FolderRefusal::HasSubfolders("Work".into())
    );
    assert!(fake.args("Email/set").is_empty(), "no mail moved");
}

#[tokio::test]
async fn without_a_trash_folder_only_an_empty_one_is_deleted() {
    let fake = FakeJmap::start().await;
    fake_old_mail(&fake);
    fake.on(
        "Mailbox/get",
        |_| json!({ "list": [{ "id": "old", "name": "Old" }] }),
    )
    .on("Mailbox/set", |_| json!({ "destroyed": ["old"] }));
    let client = fake.client();

    assert_eq!(
        refusal(delete(&client, "old").await),
        FolderRefusal::NoTrash("Old".into())
    );

    fake.on("Email/query", |_| json!({ "ids": [] }));
    delete(&client, "old").await.expect("an empty folder");
}
