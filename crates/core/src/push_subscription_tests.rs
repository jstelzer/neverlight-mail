use serde_json::{Value, json};

use super::*;
use crate::engine::error::MethodErrorKind;
use crate::fake_jmap::FakeJmap;

const NOW: &str = "2026-12-18T12:00:00Z";
const DEVICE: &str = "neverlight-ios-1";
const URL: &str = "https://apn.example/p/abc";

fn now() -> Timestamp {
    NOW.parse().expect("timestamp")
}

fn target() -> PushTarget {
    PushTarget {
        device_client_id: DEVICE.into(),
        url: URL.into(),
        p256dh: "BPUB".into(),
        auth: "AUTH".into(),
    }
}

fn sub(id: &str, device: &str, url: &str, expires: Option<&str>) -> Value {
    json!({ "id": id, "deviceClientId": device, "url": url, "expires": expires,
            "keys": null, "verificationCode": null, "types": ["EmailDelivery"] })
}

/// A fake whose `PushSubscription/get` lists `existing` and whose `/set`
/// creates `new-1` and accepts every update and destroy.
async fn fake_with(existing: Vec<Value>) -> FakeJmap {
    let fake = FakeJmap::start().await;
    fake.on(
        "PushSubscription/get",
        move |_| json!({ "list": existing, "notFound": [] }),
    );
    fake.on("PushSubscription/set", |args| {
        let mut out = json!({ "created": {}, "updated": {}, "destroyed": [] });
        if args.get("create").is_some() {
            out["created"] = json!({ "new": { "id": "new-1", "keys": null, "expires": null } });
        }
        if let Some(update) = args.get("update").and_then(Value::as_object) {
            out["updated"] = update.keys().map(|k| (k.clone(), Value::Null)).collect();
        }
        if let Some(destroy) = args.get("destroy") {
            out["destroyed"] = destroy.clone();
        }
        out
    });
    fake
}

fn the_set(fake: &FakeJmap) -> Value {
    let sets = fake.args("PushSubscription/set");
    assert_eq!(sets.len(), 1, "one /set: {sets:?}");
    sets[0].clone()
}

#[tokio::test]
async fn a_first_subscription_is_created_for_new_mail_only_with_the_keys() {
    let fake = fake_with(vec![]).await;
    let got = subscribe_at(&fake.client(), &target(), None, now())
        .await
        .expect("subscribe");
    assert_eq!(got, Subscribed::AwaitsVerification { id: "new-1".into() });
    let set = the_set(&fake);
    assert_eq!(
        set["create"]["new"],
        json!({ "deviceClientId": DEVICE, "url": URL,
                "keys": { "p256dh": "BPUB", "auth": "AUTH" }, "types": ["EmailDelivery"] })
    );
    assert_eq!(set["destroy"], json!([]));
}

#[tokio::test]
async fn the_verified_one_at_the_same_endpoint_is_kept() {
    let fake = fake_with(vec![sub("s1", DEVICE, URL, None)]).await;
    let got = subscribe_at(&fake.client(), &target(), Some("s1"), now())
        .await
        .expect("subscribe");
    assert_eq!(got, Subscribed::Verified { id: "s1".into() });
    let set = the_set(&fake);
    assert!(
        set.get("create").is_none() && set.get("update").is_none(),
        "{set}"
    );
}

#[tokio::test]
async fn a_new_endpoint_replaces_the_subscription() {
    // `url` is immutable (§7.2): a new APNs token means a new subscription.
    let fake = fake_with(vec![sub("s1", DEVICE, "https://apn.example/p/old", None)]).await;
    let got = subscribe_at(&fake.client(), &target(), Some("s1"), now())
        .await
        .expect("subscribe");
    assert_eq!(got, Subscribed::AwaitsVerification { id: "new-1".into() });
    let set = the_set(&fake);
    assert_eq!(set["destroy"], json!(["s1"]));
    assert_eq!(set["create"]["new"]["url"], URL);
}

#[tokio::test]
async fn an_unverified_one_is_replaced_so_a_lost_code_cannot_strand_it() {
    // Never verified (its code was lost): the server would never push to it.
    let fake = fake_with(vec![sub("s1", DEVICE, URL, None)]).await;
    let got = subscribe_at(&fake.client(), &target(), None, now())
        .await
        .expect("subscribe");
    assert_eq!(got, Subscribed::AwaitsVerification { id: "new-1".into() });
    assert_eq!(the_set(&fake)["destroy"], json!(["s1"]));
}

#[tokio::test]
async fn leftovers_are_destroyed_and_other_devices_left_alone() {
    let fake = fake_with(vec![
        sub("s1", DEVICE, URL, None),
        sub("s2", DEVICE, URL, None),
        sub("web", "another-client", URL, None),
    ])
    .await;
    let got = subscribe_at(&fake.client(), &target(), Some("s1"), now())
        .await
        .expect("subscribe");
    assert_eq!(got, Subscribed::Verified { id: "s1".into() });
    assert_eq!(the_set(&fake)["destroy"], json!(["s2"]));
}

#[tokio::test]
async fn one_expiring_soon_is_extended() {
    let fake = fake_with(vec![sub("s1", DEVICE, URL, Some("2026-12-19T12:00:00Z"))]).await;
    let got = subscribe_at(&fake.client(), &target(), Some("s1"), now())
        .await
        .expect("subscribe");
    assert_eq!(got, Subscribed::Verified { id: "s1".into() });
    assert_eq!(
        the_set(&fake)["update"],
        json!({ "s1": { "expires": "2026-12-25T12:00:00Z" } })
    );
}

#[tokio::test]
async fn one_with_time_left_or_no_expiry_is_not_touched() {
    for expires in [None, Some("2026-12-24T12:00:00Z")] {
        let fake = fake_with(vec![sub("s1", DEVICE, URL, expires)]).await;
        subscribe_at(&fake.client(), &target(), Some("s1"), now())
            .await
            .expect("subscribe");
        assert!(the_set(&fake).get("update").is_none(), "{expires:?}");
    }
}

#[tokio::test]
async fn verify_sends_the_code_back() {
    let fake = fake_with(vec![]).await;
    verify(&fake.client(), "new-1", "CODE")
        .await
        .expect("verify");
    assert_eq!(
        the_set(&fake),
        json!({ "update": { "new-1": { "verificationCode": "CODE" } } })
    );
}

#[tokio::test]
async fn a_refused_create_is_an_error_not_a_subscription() {
    let fake = FakeJmap::start().await;
    fake.on("PushSubscription/get", |_| json!({ "list": [] }));
    fake.on("PushSubscription/set", |_| {
        json!({ "notCreated": { "new": { "type": "invalidProperties", "properties": ["url"] } } })
    });
    let err = subscribe_at(&fake.client(), &target(), None, now())
        .await
        .expect_err("refused");
    assert!(matches!(err, JmapError::SetFailed { .. }), "{err:?}");
}

#[tokio::test]
async fn a_server_without_push_says_so() {
    // Open-source Cyrus: no PushSubscription at all.
    let fake = FakeJmap::start().await;
    let err = subscribe_at(&fake.client(), &target(), None, now())
        .await
        .expect_err("no push");
    assert!(
        matches!(
            err,
            JmapError::Method {
                kind: MethodErrorKind::UnknownMethod,
                ..
            }
        ),
        "{err:?}"
    );
    assert_eq!(fake.methods(), ["PushSubscription/get"]);
}

#[tokio::test]
async fn unsubscribe_destroys_only_this_install_s() {
    let fake = fake_with(vec![
        sub("s1", DEVICE, URL, None),
        sub("web", "another-client", URL, None),
    ])
    .await;
    assert_eq!(
        unsubscribe(&fake.client(), DEVICE)
            .await
            .expect("unsubscribe"),
        1
    );
    assert_eq!(the_set(&fake), json!({ "destroy": ["s1"] }));
}

#[tokio::test]
async fn unsubscribe_with_none_sends_no_set() {
    let fake = fake_with(vec![sub("web", "another-client", URL, None)]).await;
    assert_eq!(
        unsubscribe(&fake.client(), DEVICE)
            .await
            .expect("unsubscribe"),
        0
    );
    assert_eq!(fake.methods(), ["PushSubscription/get"]);
}

/// Diagnostics (#366): every subscription the credentials have, any
/// install's, with only the endpoint's host.
#[tokio::test]
async fn every_subscription_is_listed_with_its_host_only() {
    let mut all_types = sub("s3", "other", "", None);
    all_types["types"] = Value::Null;
    let fake = fake_with(vec![
        sub("s1", DEVICE, URL, Some("2026-12-25T00:00:00Z")),
        sub(
            "s2",
            "neverlight-mac-1",
            "https://user@relay.example:8443/p/xyz?q=1",
            None,
        ),
        all_types,
    ])
    .await;
    let listed = listed(&fake.client()).await.expect("listed");
    assert_eq!(
        listed,
        vec![
            Listed {
                id: "s1".into(),
                device_client_id: DEVICE.into(),
                host: "apn.example".into(),
                expires: Some("2026-12-25T00:00:00Z".parse().expect("timestamp")),
                types: Some(vec!["EmailDelivery".into()]),
            },
            Listed {
                id: "s2".into(),
                device_client_id: "neverlight-mac-1".into(),
                host: "relay.example:8443".into(),
                expires: None,
                types: Some(vec!["EmailDelivery".into()]),
            },
            Listed {
                id: "s3".into(),
                device_client_id: "other".into(),
                host: String::new(),
                expires: None,
                types: None,
            },
        ]
    );
}

#[tokio::test]
async fn one_subscription_is_destroyed_by_id() {
    let fake = fake_with(vec![sub("s2", "other", URL, None)]).await;
    destroy(&fake.client(), "s2").await.expect("destroy");
    assert_eq!(the_set(&fake), json!({ "destroy": ["s2"] }));
}
