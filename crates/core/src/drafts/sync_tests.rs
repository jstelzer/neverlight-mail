use serde_json::json;

use super::*;

fn saved(to: &str, attachments: Vec<AttachmentData>) -> SavedDraft {
    SavedDraft {
        draft: Draft {
            id: DraftId("d1".into()),
            account_id: "a".into(),
            from: "me@example.com".into(),
            to: to.into(),
            cc: String::new(),
            subject: "Plans".into(),
            body: "Half a thought".into(),
            in_reply_to: Some("parent@example.com".into()),
            references: Some("<root@example.com> parent@example.com".into()),
        },
        attachments,
        sync: DraftSync::LocalOnly,
        updated_at: 1,
    }
}

#[test]
fn the_server_copy_is_a_seen_draft_in_drafts() {
    let attachment = AttachmentData {
        filename: "notes.txt".into(),
        mime_type: "text/plain".into(),
        data: b"x".to_vec(),
    };
    let email = email_create(
        &saved("Them <them@example.com>", vec![attachment]),
        &["B1".into()],
        "mb-drafts",
    );

    assert_eq!(email["mailboxIds"], json!({ "mb-drafts": true }));
    assert_eq!(email["keywords"], json!({ "$draft": true, "$seen": true }));
    assert_eq!(email["from"], json!([{ "email": "me@example.com" }]));
    assert_eq!(
        email["to"],
        json!([{ "name": "Them", "email": "them@example.com" }])
    );
    assert_eq!(email["bodyValues"]["text"]["value"], "Half a thought");
    assert_eq!(email["inReplyTo"], json!(["parent@example.com"]));
    assert_eq!(
        email["references"],
        json!(["root@example.com", "parent@example.com"]),
        "without angle brackets, even if one slipped in"
    );
    assert_eq!(email["attachments"][0]["blobId"], "B1");
    assert_eq!(email["attachments"][0]["name"], "notes.txt");
}

#[test]
fn half_typed_recipients_are_kept_as_typed() {
    assert_eq!(
        recipients("jo, bob@"),
        json!([{ "email": "jo" }, { "email": "bob@" }])
    );
    assert_eq!(
        recipients("Bob <bob@example.com>, jo"),
        json!([{ "name": "Bob", "email": "bob@example.com" }, { "email": "jo" }]),
        "what parses is kept parsed"
    );
    assert_eq!(recipients(""), json!([]));
    assert!(email_create(&saved("", vec![]), &[], "mb")
        .get("attachments")
        .is_none());
}

#[test]
fn server_addresses_read_back_as_typed() {
    let list = json!([
        { "name": "Them, Inc", "email": "them@example.com" },
        { "name": null, "email": "you@example.com" },
    ]);
    assert_eq!(
        addresses(&list),
        "\"Them, Inc\" <them@example.com>, you@example.com"
    );
    assert_eq!(addresses(&Value::Null), "");
}
