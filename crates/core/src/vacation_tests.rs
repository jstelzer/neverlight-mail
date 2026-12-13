use serde_json::json;

use super::*;
use crate::engine::capabilities::CapabilityAccounts;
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
        capability_accounts: CapabilityAccounts {
            vacation: Some("vac".into()),
            ..CapabilityAccounts::default()
        },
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

fn plus_one() -> TimeZone {
    TimeZone::fixed(jiff::tz::offset(1))
}

#[test]
fn a_typed_day_is_its_start_in_the_given_zone() {
    let day = parse_day(" 2026-12-20 ", &plus_one(), None).expect("day");
    assert_eq!(day, Some(at("2026-12-19T23:00:00Z")));
    assert_eq!(day_of(day.unwrap(), &plus_one()), "2026-12-20");
}

#[test]
fn a_blank_day_is_none_and_a_bad_one_says_so() {
    assert_eq!(parse_day("", &plus_one(), None), Ok(None));
    assert_eq!(
        parse_day("Dec 20", &plus_one(), None),
        Err(BadDay("Dec 20".into()))
    );
    assert!(parse_day("2026-02-30", &plus_one(), None).is_err());
}

#[test]
fn an_untouched_day_keeps_its_time() {
    let was = at("2026-12-20T14:30:00Z");
    let shown = day_of(was, &plus_one());
    assert_eq!(parse_day(&shown, &plus_one(), Some(was)), Ok(Some(was)));
    // Changed: the start of the new day.
    assert_eq!(
        parse_day("2026-12-21", &plus_one(), Some(was)),
        Ok(Some(at("2026-12-20T23:00:00Z")))
    );
}

#[test]
fn the_summary_says_what_it_does_in_local_days() {
    let tz = plus_one();
    let until = Some(at("2027-01-02T23:00:00Z"));
    assert_eq!(summary_at(Effect::Off, &tz), None);
    assert_eq!(
        summary_at(Effect::Replying { until: None }, &tz).as_deref(),
        Some("replying")
    );
    assert_eq!(
        summary_at(Effect::Replying { until }, &tz).as_deref(),
        Some("replying until 2027-01-03")
    );
    assert_eq!(
        summary_at(
            Effect::Scheduled {
                from: at("2026-12-19T23:00:00Z"),
                until
            },
            &tz
        )
        .as_deref(),
        Some("replying from 2026-12-20")
    );
    assert!(summary_at(Effect::Ended, &tz).is_some());
}

#[test]
fn a_form_round_trips_and_a_blank_subject_is_the_servers() {
    let tz = plus_one();
    let mut was = on(Some("2026-12-19T23:00:00Z"), Some("2027-01-02T23:00:00Z"));
    was.subject = Some("Out".into());
    let mut form = VacationForm::new_in(&was, &tz);
    assert_eq!(
        (
            form.from.as_str(),
            form.back.as_str(),
            form.subject.as_str()
        ),
        ("2026-12-20", "2027-01-03", "Out")
    );
    assert_eq!(form.response_in(&was, &tz), Ok(was.clone()));

    form.subject = "  ".into();
    form.back.clear();
    let changed = form.response_in(&was, &tz).expect("response");
    assert_eq!((changed.subject, changed.until), (None, None));

    form.from = "soon".into();
    assert_eq!(form.response_in(&was, &tz), Err(BadDay("soon".into())));
}
