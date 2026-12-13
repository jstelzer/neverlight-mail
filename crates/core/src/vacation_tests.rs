use serde_json::json;

use super::*;
use crate::engine::session::JmapSession;
use crate::fake_jmap::FakeJmap;

fn at(s: &str) -> Timestamp {
    s.parse().expect("timestamp")
}

fn on(from: Option<&str>, until: Option<&str>) -> VacationResponse {
    VacationResponse {
        reply: AutoReply::On,
        from: from.map(at),
        until: until.map(at),
        subject: None,
        text: "Away".into(),
    }
}

/// A client for `fake` whose session offers the vacation response in
/// account `vac`.
fn offering(fake: &FakeJmap) -> JmapClient {
    let session = JmapSession {
        vacation_account: Some("vac".into()),
        ..JmapSession::for_test(fake.base())
    };
    crate::test_http::client(fake.base(), session)
}

/// The `using` of every API request the fake received.
fn usings(fake: &FakeJmap) -> Vec<Vec<String>> {
    fake.requests()
        .iter()
        .filter(|r| r.method == "POST")
        .map(|r| {
            let body: Value = serde_json::from_slice(&r.body).expect("json");
            serde_json::from_value(body["using"].clone()).expect("using")
        })
        .collect()
}

#[test]
fn off_is_off_whatever_its_dates() {
    let v = VacationResponse {
        reply: AutoReply::Off,
        ..on(Some("2026-01-01T00:00:00Z"), None)
    };
    assert_eq!(v.effect(at("2026-06-01T00:00:00Z")), Effect::Off);
}

#[test]
fn the_window_starts_at_from_and_ends_before_until() {
    let v = on(Some("2026-12-20T00:00:00Z"), Some("2027-01-03T00:00:00Z"));
    let until = Some(at("2027-01-03T00:00:00Z"));
    assert_eq!(
        v.effect(at("2026-12-19T23:59:59Z")),
        Effect::Scheduled {
            from: at("2026-12-20T00:00:00Z"),
            until
        }
    );
    assert_eq!(
        v.effect(at("2026-12-20T00:00:00Z")),
        Effect::Replying { until }
    );
    assert_eq!(
        v.effect(at("2027-01-02T23:59:59Z")),
        Effect::Replying { until }
    );
    assert_eq!(v.effect(at("2027-01-03T00:00:00Z")), Effect::Ended);
}

#[test]
fn no_dates_replies_from_now_until_turned_off() {
    assert_eq!(
        on(None, None).effect(at("2030-01-01T00:00:00Z")),
        Effect::Replying { until: None }
    );
}

#[test]
fn a_window_ending_before_it_starts_is_refused() {
    let same = on(Some("2026-12-20T00:00:00Z"), Some("2026-12-20T00:00:00Z"));
    assert!(matches!(same.check(), Err(VacationError::EndsBeforeStart)));
    let backwards = on(Some("2026-12-20T00:00:00Z"), Some("2026-12-19T00:00:00Z"));
    assert!(matches!(
        backwards.check(),
        Err(VacationError::EndsBeforeStart)
    ));
    assert!(on(Some("2026-12-20T00:00:00Z"), None).check().is_ok());
    assert!(on(None, Some("2026-12-20T00:00:00Z")).check().is_ok());
}

#[test]
fn saving_sends_every_property_in_whole_utc_seconds_and_no_html() {
    let mut v = on(Some("2026-12-20T09:30:00.750Z"), None);
    v.subject = Some("Out".into());
    assert_eq!(
        patch(&v),
        json!({
            "isEnabled": true,
            "fromDate": "2026-12-20T09:30:00Z",
            "toDate": null,
            "subject": "Out",
            "textBody": "Away",
            "htmlBody": null,
        })
    );
}

#[test]
fn an_html_only_reply_reads_as_its_text() {
    let v = parse(&json!({
        "id": "singleton",
        "isEnabled": true,
        "htmlBody": "<p>Back <b>Monday</b></p>",
    }))
    .expect("parse");
    assert_eq!(v.text.trim(), "Back Monday");
    assert_eq!((v.from, v.until, v.subject), (None, None, None));
}

#[test]
fn a_date_that_isnt_one_is_a_protocol_error() {
    let e = parse(&json!({ "isEnabled": false, "fromDate": "next week" })).unwrap_err();
    assert!(matches!(e, JmapError::Protocol(_)), "{e}");
}

#[tokio::test]
async fn without_the_capability_nothing_is_sent() {
    let fake = FakeJmap::start().await;
    let client = fake.client();
    assert_eq!(get(&client).await.expect("get"), None);
    assert!(matches!(
        set(&client, &on(None, None)).await,
        Err(VacationError::NotOffered)
    ));
    assert!(fake.requests().is_empty());
}

#[tokio::test]
async fn it_is_read_from_its_account_using_its_capability() {
    let fake = FakeJmap::start().await;
    fake.on("VacationResponse/get", |_| {
        json!({ "list": [{
            "id": "singleton", "isEnabled": true,
            "fromDate": "2026-12-20T00:00:00Z", "toDate": null,
            "subject": null, "textBody": "Away", "htmlBody": "<p>Away</p>",
        }]})
    });
    let got = get(&offering(&fake)).await.expect("get");
    assert_eq!(got, Some(on(Some("2026-12-20T00:00:00Z"), None)));
    assert_eq!(fake.args("VacationResponse/get")[0]["accountId"], "vac");
    assert!(usings(&fake)[0].iter().any(|c| c == CAP_VACATION));
}

#[tokio::test]
async fn it_is_saved_to_its_account() {
    let fake = FakeJmap::start().await;
    fake.on(
        "VacationResponse/set",
        |_| json!({ "updated": { "singleton": null } }),
    );
    set(&offering(&fake), &on(None, None)).await.expect("set");
    let args = &fake.args("VacationResponse/set")[0];
    assert_eq!(args["accountId"], "vac");
    assert_eq!(args["update"]["singleton"]["isEnabled"], true);
    assert!(usings(&fake)[0].iter().any(|c| c == CAP_VACATION));
}

#[tokio::test]
async fn a_backwards_window_is_refused_before_sending() {
    let fake = FakeJmap::start().await;
    let backwards = on(Some("2026-12-20T00:00:00Z"), Some("2026-12-19T00:00:00Z"));
    assert!(matches!(
        set(&offering(&fake), &backwards).await,
        Err(VacationError::EndsBeforeStart)
    ));
    assert!(fake.requests().is_empty());
}

#[tokio::test]
async fn the_servers_refusal_is_its_set_error() {
    let fake = FakeJmap::start().await;
    fake.on("VacationResponse/set", |_| {
        json!({ "notUpdated": { "singleton": { "type": "invalidProperties", "properties": ["toDate"] } } })
    });
    let e = set(&offering(&fake), &on(None, None)).await.unwrap_err();
    assert!(
        matches!(e, VacationError::Server(JmapError::SetFailed { .. })),
        "{e}"
    );
}
