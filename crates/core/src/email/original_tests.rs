use serde_json::json;

use super::*;
use crate::fake_jmap::FakeJmap;

fn email(html_body: Value, values: Value, attachments: Value) -> Value {
    json!({ "id": "M1", "htmlBody": html_body, "bodyValues": values, "attachments": attachments })
}

#[test]
fn the_html_is_the_html_parts_in_order() {
    let e = email(
        json!([
            { "partId": "1", "type": "text/html" },
            { "partId": "2", "type": "image/png", "blobId": "B2", "cid": "<a@x>" },
            { "partId": "3", "type": "TEXT/HTML" },
        ]),
        json!({ "1": { "value": "<p>one</p>" }, "3": { "value": "<p>two</p>" } }),
        json!([]),
    );
    assert_eq!(html_of(&e).as_deref(), Some("<p>one</p><p>two</p>"));
}

#[test]
fn a_message_with_only_plain_text_has_no_html() {
    // RFC 8621: htmlBody falls back to the text parts when there's no HTML.
    let e = email(
        json!([{ "partId": "1", "type": "text/plain" }]),
        json!({ "1": { "value": "Hi" } }),
        json!([]),
    );
    assert_eq!(html_of(&e), None);
    assert_eq!(html_of(&json!({ "id": "M1" })), None);
}

#[test]
fn inline_parts_are_the_media_with_a_content_id_each_once() {
    let e = email(
        json!([
            { "partId": "1", "type": "text/html" },
            { "partId": "2", "type": "image/PNG", "blobId": "B2", "cid": " <logo@shop.example> ", "size": 10 },
            { "partId": "3", "type": "image/gif", "blobId": "B3", "size": 10 },
        ]),
        json!({ "1": { "value": "<p>Hi</p>" } }),
        json!([
            { "partId": "4", "type": "image/png", "blobId": "B2", "cid": "<logo@shop.example>", "size": 10 },
            { "partId": "5", "type": "video/mp4", "blobId": "B5", "cid": "clip", "size": 10 },
            { "partId": "6", "type": "application/pdf", "blobId": "B6", "cid": "<doc>", "size": 10 },
            { "partId": "7", "type": "image/jpeg", "cid": "<no-blob>", "size": 10 },
            { "partId": "8", "type": "image/jpeg", "blobId": "B8", "cid": "<>", "size": 10 },
        ]),
    );
    assert_eq!(
        inline_parts(&e),
        vec![
            PartRef {
                content_id: "logo@shop.example".into(),
                mime_type: "image/png".into(),
                blob_id: "B2".into(),
            },
            PartRef {
                content_id: "clip".into(),
                mime_type: "video/mp4".into(),
                blob_id: "B5".into(),
            },
        ]
    );
}

#[test]
fn inline_parts_stay_within_the_size_limits() {
    let part = |cid: &str, size: u64| json!({ "type": "image/png", "blobId": cid, "cid": cid, "size": size });
    let e = email(
        json!([]),
        json!({}),
        json!([
            part("huge", MAX_PART_BYTES + 1),
            part("a", MAX_PART_BYTES),
            part("b", MAX_PART_BYTES),
            part("c", MAX_PART_BYTES),
            part("small", 1),
        ]),
    );
    let ids: Vec<String> = inline_parts(&e).into_iter().map(|p| p.content_id).collect();
    assert_eq!(ids, ["a", "b", "small"]);
}

#[tokio::test]
async fn the_original_is_prepared_before_its_returned() {
    let fake = FakeJmap::start().await;
    fake.on("Email/get", |_| {
        json!({ "list": [{
            "id": "M1",
            "from": [{ "name": "Shop", "email": "News@Shop.Example" }],
            "header:Authentication-Results:asText:all": [
                "mx.mine; dmarc=pass header.from=shop.example",
                "mx.forged; dmarc=fail header.from=shop.example",
            ],
            "htmlBody": [{ "partId": "1", "type": "text/html" }],
            "bodyValues": { "1": { "value":
                "<head><link rel=preconnect href=https://t.example/></head><p>Hi <a href=\"https://shop.example/\">shop</a></p>" } },
            "attachments": [],
        }]})
    });
    let got = get_original(&fake.client(), "M1").await.expect("original");
    assert_eq!(
        got,
        OriginalBody::Html(Original {
            html: "<head></head><p>Hi <a href=\"https://shop.example/\">shop</a></p>".into(),
            parts: vec![],
            links: vec![OriginalLink {
                url: "https://shop.example/".into(),
                text: "shop".into(),
            }],
            from: vec!["news@shop.example".into()],
            dmarc: crate::engine::trust::Dmarc::Pass {
                domain: "shop.example".into()
            },
        })
    );
    let args = &fake.args("Email/get")[0];
    assert_eq!(args["ids"], json!(["M1"]));
    assert_eq!(args["fetchHTMLBodyValues"], true);
    let properties = args["properties"].as_array().expect("properties");
    assert!(properties.contains(&json!("header:Authentication-Results:asText:all")));
}

#[tokio::test]
async fn a_message_without_html_says_so() {
    let fake = FakeJmap::start().await;
    fake.on("Email/get", |_| {
        json!({ "list": [{
            "id": "M1",
            "htmlBody": [{ "partId": "1", "type": "text/plain" }],
            "bodyValues": { "1": { "value": "Hi" } },
            "attachments": [],
        }]})
    });
    let got = get_original(&fake.client(), "M1").await.expect("original");
    assert_eq!(got, OriginalBody::NoHtml);
}

#[tokio::test]
async fn html_that_cant_be_prepared_is_unshowable() {
    let fake = FakeJmap::start().await;
    let nested = "<noscript>".repeat(20) + "x" + &"</noscript>".repeat(20);
    fake.on("Email/get", move |_| {
        json!({ "list": [{
            "id": "M1",
            "htmlBody": [{ "partId": "1", "type": "text/html" }],
            "bodyValues": { "1": { "value": nested } },
            "attachments": [],
        }]})
    });
    let got = get_original(&fake.client(), "M1").await.expect("original");
    assert!(matches!(got, OriginalBody::Unshowable(_)), "{got:?}");
}

#[tokio::test]
async fn a_missing_message_is_an_error() {
    let fake = FakeJmap::start().await;
    fake.on("Email/get", |_| json!({ "list": [], "notFound": ["M1"] }));
    assert!(get_original(&fake.client(), "M1").await.is_err());
}
