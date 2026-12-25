use neverlight_mail_oauth::OAuthError;

use super::*;
use serde_json::json;

#[test]
fn http_statuses_map_to_what_to_do() {
    let api = |code: u16| {
        let status = reqwest::StatusCode::from_u16(code).unwrap();
        JmapError::from_status(status, None).recovery()
    };
    assert_eq!(api(401), Recovery::Reconnect);
    assert_eq!(api(403), Recovery::Reconnect);
    assert_eq!(api(429), Recovery::RetryLater);
    assert_eq!(api(503), Recovery::RetryLater);
    assert_eq!(api(400), Recovery::Permanent);

    let session = |code: u16| {
        ConnectError::from_status(reqwest::StatusCode::from_u16(code).unwrap()).recovery()
    };
    assert_eq!(session(401), Recovery::NeedsCredentials);
    assert_eq!(session(403), Recovery::NeedsCredentials);
    assert_eq!(session(502), Recovery::RetryLater);
    assert_eq!(session(404), Recovery::Permanent);
}

#[test]
fn method_errors_map_to_what_to_do() {
    let of = |t: &str| {
        JmapError::Method {
            method: "Email/changes".into(),
            kind: MethodErrorKind::from_type(t),
            description: String::new(),
        }
        .recovery()
    };
    assert_eq!(of("cannotCalculateChanges"), Recovery::Resync);
    assert_eq!(of("stateMismatch"), Recovery::Resync);
    assert_eq!(of("serverUnavailable"), Recovery::RetryLater);
    assert_eq!(of("invalidArguments"), Recovery::Permanent);
    assert_eq!(
        MethodErrorKind::from_type("somethingNew"),
        MethodErrorKind::Other("somethingNew".into())
    );
}

#[test]
fn a_refused_grant_needs_a_new_sign_in_but_an_unreachable_endpoint_does_not() {
    let refused = |status: u16, error: Option<&str>| {
        ConnectError::Refresh(OAuthError::Token {
            status,
            error: error.map(str::to_string),
            description: None,
        })
        .recovery()
    };
    assert_eq!(
        refused(400, Some("invalid_grant")),
        Recovery::NeedsCredentials
    );
    assert_eq!(
        refused(401, Some("invalid_client")),
        Recovery::NeedsCredentials
    );
    assert_eq!(refused(503, None), Recovery::RetryLater);
    assert_eq!(refused(429, None), Recovery::RetryLater);
}

#[test]
fn check_set_reports_the_first_failure_of_any_kind() {
    assert!(check_set(&json!({"updated": {"M1": null}}), "Email/set").is_ok());

    let err = check_set(
        &json!({"notUpdated": {"M1": {"type": "notFound"}}}),
        "Email/set",
    )
    .unwrap_err();
    assert!(matches!(
        err,
        JmapError::SetFailed { ref id, kind: SetErrorKind::NotFound, .. } if id == "M1"
    ));

    let err = check_set(
        &json!({"notCreated": {"draft": {"type": "overQuota", "description": "full"}}}),
        "Email/set",
    )
    .unwrap_err();
    assert!(matches!(
        err,
        JmapError::SetFailed { kind: SetErrorKind::OverQuota, description: Some(ref d), .. } if d == "full"
    ));

    let err = check_set(
        &json!({"notDestroyed": {"X": {"type": "mailboxHasEmail"}}}),
        "Mailbox/set",
    )
    .unwrap_err();
    assert!(matches!(
        err,
        JmapError::SetFailed {
            kind: SetErrorKind::MailboxHasEmail,
            ..
        }
    ));
}

#[test]
fn a_concurrent_change_arrives_as_forbidden() {
    // Stalwart's refusal (#24): retried by intent later, not here.
    let err = check_set(
        &json!({"notUpdated": {"M1": {
            "type": "forbidden",
            "description": "Another process modified this message, please try again."
        }}}),
        "Email/set",
    )
    .unwrap_err();
    assert!(matches!(
        err,
        JmapError::SetFailed {
            kind: SetErrorKind::Forbidden,
            ..
        }
    ));
    assert_eq!(err.recovery(), Recovery::Permanent);
    assert_eq!(
        SetErrorKind::from_type("brandNew"),
        SetErrorKind::Other("brandNew".into())
    );
}

#[test]
fn a_failure_keeps_the_recovery_and_the_text() {
    let failure = Failure::from(JmapError::Unauthorized { status: 401 });
    assert_eq!(failure.recovery, Recovery::Reconnect);
    assert_eq!(
        failure.to_string(),
        "The server refused the request (HTTP 401)"
    );
}

#[test]
fn request_level_errors_are_read_from_problem_json() {
    let status = reqwest::StatusCode::BAD_REQUEST;
    let body = |v: serde_json::Value| v.to_string().into_bytes();

    let err = JmapError::from_failed_call(
        status,
        None,
        &body(json!({ "type": "urn:ietf:params:jmap:error:unknownCapability", "status": 400 })),
    );
    assert!(matches!(
        err,
        JmapError::Request {
            kind: RequestErrorKind::UnknownCapability,
            ..
        }
    ));
    let err = JmapError::from_failed_call(
        status,
        None,
        &body(json!({ "type": "urn:ietf:params:jmap:error:limit",
                      "limit": "maxConcurrentRequests" })),
    );
    assert_eq!(err.recovery(), Recovery::RetryLater);
    assert!(err.is_concurrency_limit());

    // Not problem+json: the status, as before.
    let err = JmapError::from_failed_call(status, None, b"<html>Bad</html>");
    assert!(
        matches!(err, JmapError::Status { status: 400, .. }),
        "{err:?}"
    );
}
