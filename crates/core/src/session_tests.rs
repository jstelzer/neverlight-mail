use super::*;
use serde_json::json;

use crate::engine::contacts::CAP_CONTACTS;
use crate::engine::masked_email::CAP_MASKED_EMAIL;
use crate::engine::vacation::CAP_VACATION;

#[test]
fn parses_fastmail_session() {
    let json = serde_json::json!({
        "capabilities": {
            "urn:ietf:params:jmap:core": {
                "maxObjectsInGet": 1000,
                "maxObjectsInSet": 500,
                "maxCallsInRequest": 64
            },
            "urn:ietf:params:jmap:mail": {},
            "urn:ietf:params:jmap:submission": {}
        },
        "accounts": {
            "u1234": {
                "name": "test@fastmail.com",
                "isPersonal": true,
                "accountCapabilities": {
                    "urn:ietf:params:jmap:mail": {}
                }
            }
        },
        "apiUrl": "https://api.fastmail.com/jmap/api/",
        "uploadUrl": "https://api.fastmail.com/jmap/upload/{accountId}/",
        "downloadUrl": "https://api.fastmail.com/jmap/download/{accountId}/{blobId}/{name}?type={type}",
        "eventSourceUrl": "https://api.fastmail.com/jmap/event/",
        "state": "sess001"
    });

    let session = JmapSession::parse(&json).unwrap();
    assert_eq!(session.account_id, "u1234");
    assert_eq!(session.api_url, "https://api.fastmail.com/jmap/api/");
    assert_eq!(session.max_objects_in_get, 1000);
    assert_eq!(session.max_calls_in_request, 64);
    assert!(session.event_source_url.is_some());
    assert!(session.supports_push);
    assert!(session.supports_submission);
}

#[test]
fn picks_mail_capable_account_over_non_mail() {
    let json = serde_json::json!({
        "capabilities": {
            "urn:ietf:params:jmap:core": {},
            "urn:ietf:params:jmap:mail": {}
        },
        "accounts": {
            "u-contacts": {
                "name": "contacts",
                "isPersonal": true,
                "accountCapabilities": {
                    "urn:ietf:params:jmap:contacts": {}
                }
            },
            "u-mail": {
                "name": "mail",
                "isPersonal": true,
                "accountCapabilities": {
                    "urn:ietf:params:jmap:mail": {},
                    "urn:ietf:params:jmap:submission": {}
                }
            }
        },
        "apiUrl": "https://api.example.com/jmap/",
        "state": "s1"
    });

    let session = JmapSession::parse(&json).unwrap();
    assert_eq!(session.account_id, "u-mail");
}

#[test]
fn rejects_session_without_mail_capability() {
    let json = serde_json::json!({
        "capabilities": {
            "urn:ietf:params:jmap:core": {}
        },
        "accounts": {"u1": {"isPersonal": true}},
        "apiUrl": "https://example.com/jmap/"
    });
    assert!(JmapSession::parse(&json).is_err());
}

#[test]
fn basic_auth_encoding() {
    let auth = basic_auth("user", "pass");
    assert_eq!(auth, "Basic dXNlcjpwYXNz");
}

// -- which account (#101) ----------------------------------------------------

/// A session listing `accounts` (id → isPersonal), each with mail, and
/// `primary` as `primaryAccounts` for mail, if given.
fn session_with(accounts: &[(&str, bool)], primary: Option<&str>) -> serde_json::Value {
    let mut listed = serde_json::Map::new();
    for (id, personal) in accounts {
        listed.insert(
            (*id).to_owned(),
            json!({
                "isPersonal": personal,
                "accountCapabilities": {"urn:ietf:params:jmap:mail": {}},
            }),
        );
    }
    let mut session = json!({
        "capabilities": {"urn:ietf:params:jmap:core": {}, "urn:ietf:params:jmap:mail": {}},
        "accounts": listed,
        "apiUrl": "https://example.com/api",
        "state": "s1",
    });
    if let Some(primary) = primary {
        session["primaryAccounts"] = json!({ "urn:ietf:params:jmap:mail": primary });
    }
    session
}

fn chosen(session: &serde_json::Value) -> String {
    JmapSession::parse(session).expect("parse").account_id
}

#[test]
fn the_primary_mail_account_wins_over_the_first_listed() {
    // A shared account that sorts first (accounts are a JSON object, so
    // their order isn't the server's) and is even marked personal.
    let session = session_with(&[("a-shared", true), ("z-mine", true)], Some("z-mine"));
    assert_eq!(chosen(&session), "z-mine");
}

#[test]
fn without_primary_accounts_the_first_personal_mail_account_is_guessed() {
    let session = session_with(&[("shared", false), ("mine", true)], None);
    assert_eq!(chosen(&session), "mine");
}

#[test]
fn a_primary_account_the_session_doesnt_list_falls_back_to_the_guess() {
    let session = session_with(&[("shared", false), ("mine", true)], Some("gone"));
    assert_eq!(chosen(&session), "mine");
}

// -08 §7.2: where the session says to send the credential

fn endpoints(api: &str, download: &str) -> JmapSession {
    JmapSession {
        api_url: api.into(),
        download_url: download.into(),
        ..JmapSession::for_test("https://mail.example.com")
    }
}

#[test]
fn an_https_session_may_name_https_endpoints_elsewhere() {
    let session = endpoints(
        "https://api.example.net/jmap/api/",
        "https://dl.example.net/{accountId}/{blobId}/{name}?type={type}",
    );
    assert_eq!(
        session.check_endpoints("https://mail.example.com/jmap/session"),
        Ok(())
    );
}

#[test]
fn an_https_session_naming_a_plain_http_endpoint_is_refused() {
    let session = endpoints("http://api.example.com/jmap/api/", "https://x/{blobId}");
    let err = session
        .check_endpoints("https://mail.example.com/jmap/session")
        .expect_err("http apiUrl");
    assert!(err.contains("apiUrl"), "{err}");
}

#[test]
fn a_template_in_an_endpoints_host_is_refused() {
    for download in [
        "https://{accountId}.example.com/{blobId}",
        "{scheme}://example.com/{blobId}",
    ] {
        let session = endpoints("https://api.example.com/", download);
        let err = session
            .check_endpoints("https://mail.example.com/jmap/session")
            .expect_err(download);
        assert!(err.contains("downloadUrl"), "{download}: {err}");
    }
}

#[test]
fn a_plain_http_test_server_may_name_http_endpoints() {
    let session = JmapSession::for_test("http://127.0.0.1:18090");
    assert_eq!(
        session.check_endpoints("http://127.0.0.1:18090/jmap/session"),
        Ok(())
    );
}

/// A session whose mail account `m` and second account `c` carry the
/// given capabilities, with `primary` as the vacation response's primary.
fn vacation_session(mail_caps: &[&str], other_caps: &[&str], primary: Option<&str>) -> JmapSession {
    let caps = |names: &[&str]| -> serde_json::Value {
        names.iter().map(|n| (n.to_string(), json!({}))).collect()
    };
    let mut primaries = json!({ "urn:ietf:params:jmap:mail": "m" });
    if let Some(p) = primary {
        primaries[CAP_VACATION] = json!(p);
    }
    JmapSession::parse(&json!({
        "capabilities": { "urn:ietf:params:jmap:core": {}, "urn:ietf:params:jmap:mail": {}, CAP_VACATION: {} },
        "accounts": {
            "m": { "isPersonal": true, "accountCapabilities": caps(mail_caps) },
            "c": { "isPersonal": true, "accountCapabilities": caps(other_caps) },
        },
        "primaryAccounts": primaries,
        "apiUrl": "https://example.com/api",
        "state": "s",
    }))
    .expect("session")
}

#[test]
fn the_vacation_response_is_in_its_primary_account() {
    let session = vacation_session(
        &["urn:ietf:params:jmap:mail", CAP_VACATION],
        &[CAP_VACATION],
        Some("c"),
    );
    assert_eq!(session.capability_accounts.vacation.as_deref(), Some("c"));
}

#[test]
fn without_a_primary_the_mail_accounts_vacation_response_is_used() {
    let session = vacation_session(&["urn:ietf:params:jmap:mail", CAP_VACATION], &[], None);
    assert_eq!(session.capability_accounts.vacation.as_deref(), Some("m"));
}

#[test]
fn a_primary_without_the_capability_falls_back_to_the_mail_account() {
    let session = vacation_session(&["urn:ietf:params:jmap:mail", CAP_VACATION], &[], Some("c"));
    assert_eq!(session.capability_accounts.vacation.as_deref(), Some("m"));
}

#[test]
fn no_account_with_the_capability_means_no_vacation_response() {
    // Fastmail's API tokens: the session lists none in any account.
    let session = vacation_session(&["urn:ietf:params:jmap:mail"], &[], None);
    assert_eq!(session.capability_accounts.vacation, None);
}

#[test]
fn masked_email_is_found_like_the_vacation_response() {
    let session = vacation_session(
        &["urn:ietf:params:jmap:mail", CAP_VACATION, CAP_MASKED_EMAIL],
        &[],
        None,
    );
    assert_eq!(
        session.capability_accounts.masked_email.as_deref(),
        Some("m")
    );
    let without = vacation_session(&["urn:ietf:params:jmap:mail", CAP_VACATION], &[], None);
    assert_eq!(without.capability_accounts.masked_email, None);
}

#[test]
fn every_account_with_contacts_is_listed_the_primary_first() {
    // Fastmail: the user's own address book, and the organization's shared
    // one in an account of its own.
    let json = serde_json::json!({
        "primaryAccounts": { CAP_CONTACTS: "u1" },
        "accounts": {
            "a0": { "accountCapabilities": { CAP_CONTACTS: {} } },
            "u1": { "accountCapabilities": { "urn:ietf:params:jmap:mail": {}, CAP_CONTACTS: {} } },
            "z9": { "accountCapabilities": { "urn:ietf:params:jmap:mail": {} } },
        },
    });
    assert_eq!(CapabilityAccounts::of(&json, "u1").contacts, ["u1", "a0"]);
    let none = serde_json::json!({ "accounts": { "u1": { "accountCapabilities": {} } } });
    assert!(CapabilityAccounts::of(&none, "u1").contacts.is_empty());
}
