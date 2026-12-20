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
            bcc: String::new(),
            subject: "Plans".into(),
            body: "Half a thought".into(),
            in_reply_to: Some("parent@example.com".into()),
            references: Some("<root@example.com> parent@example.com".into()),
            responds_to: None,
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
fn the_server_copy_keeps_bcc() {
    let mut draft = saved("them@example.com", vec![]);
    draft.draft.bcc = "Boss <boss@example.com>".into();
    let email = email_create(&draft, &[], "mb");
    assert_eq!(
        email["bcc"],
        json!([{ "name": "Boss", "email": "boss@example.com" }])
    );
    assert_eq!(
        email_create(&saved("x@example.com", vec![]), &[], "mb")["bcc"],
        json!([])
    );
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
    assert!(
        email_create(&saved("", vec![]), &[], "mb")
            .get("attachments")
            .is_none()
    );
}

#[test]
fn server_addresses_read_back_as_typed() {
    let list = json!([
        { "name": "Them, Inc", "email": "them@example.com" },
        { "name": null, "email": "you@example.com" },
    ]);
    let typed = "\"Them, Inc\" <them@example.com>, you@example.com";
    assert_eq!(draft_recipients(&list, None), typed);
    assert_eq!(draft_recipients(&list, Some(typed)), typed);
}

#[test]
fn recipients_keep_what_the_server_could_not_parse() {
    // Cyrus: the raw header keeps `jo`, the parsed list drops it.
    let parsed = json!([{"name": "Bob", "email": "bob@x.test"}]);
    assert_eq!(
        draft_recipients(&parsed, Some(" Bob <bob@x.test>, jo")),
        "Bob <bob@x.test>, jo"
    );
    // Stalwart: both have it, the header as `<jo>`; nothing doubles.
    let parsed = json!([{"name": "Bob", "email": "bob@x.test"}, {"name": null, "email": "jo"}]);
    assert_eq!(
        draft_recipients(&parsed, Some("\"Bob\" <bob@x.test>, <jo>")),
        "Bob <bob@x.test>, jo"
    );
}

#[test]
fn recipients_take_decoded_names_and_survive_folding() {
    // The parsed name is decoded; the raw one is an encoded word.
    let parsed =
        json!([{"name": "Zoë", "email": "zoe@x.test"}, {"name": "Al", "email": "al@x.test"}]);
    let raw = " =?UTF-8?Q?Zo=C3=AB?= <zoe@x.test>,\r\n Al <al@x.test>";
    assert_eq!(
        draft_recipients(&parsed, Some(raw)),
        "Zoë <zoe@x.test>, Al <al@x.test>"
    );
    // No raw header: the parsed list as is.
    assert_eq!(
        draft_recipients(&parsed, None),
        "Zoë <zoe@x.test>, Al <al@x.test>"
    );
    assert_eq!(draft_recipients(&json!(null), None), "");
}

#[test]
fn a_resumed_body_has_lf_line_endings() {
    // James returns CRLF; Stalwart and Cyrus return what was sent.
    let email = json!({
        "textBody": [{"partId": "1"}, {"partId": "2"}],
        "bodyValues": {
            "1": {"value": "First line\r\nSecond line"},
            "2": {"value": "Third line\nFourth line"},
        },
    });
    assert_eq!(
        draft_body(&email),
        "First line\nSecond line\nThird line\nFourth line"
    );
}

#[tokio::test]
async fn an_upload_refused_as_too_large_names_the_file() {
    use crate::engine::session::JmapSession;
    use crate::test_http::{self, Step};

    let base = test_http::serve_once(vec![Step::text(
        "HTTP/1.1 413 Payload Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
    )])
    .await;
    let client = test_http::client(&base, JmapSession::for_test(&base));
    let attachment = AttachmentData {
        filename: "scan.pdf".into(),
        mime_type: "application/pdf".into(),
        data: vec![0; 64],
    };
    let err = upload_attachment(&client, &attachment).await.unwrap_err();
    let JmapError::Attachments(refusal) = err else {
        panic!("{err:?}");
    };
    assert_eq!(
        refusal.to_string(),
        "the server refused scan.pdf as too large"
    );
}
