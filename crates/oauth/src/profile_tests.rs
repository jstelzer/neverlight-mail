//! The -08 checks, one requirement at a time.

use super::*;
use crate::test_server::conforming_metadata;

const ISSUER: &str = "https://auth.example.com";
const MAIL: &str = "urn:ietf:params:oauth:scope:mail";

fn metadata() -> OAuthMetadata {
    OAuthMetadata {
        protected_resources: None,
        ..conforming_metadata(ISSUER)
    }
}

fn problems(metadata: &OAuthMetadata) -> String {
    match check_metadata(metadata, ISSUER) {
        Ok(()) => String::new(),
        Err(e) => e.to_string(),
    }
}

// §3.1: the issuer identifier

#[test]
fn an_https_issuer_with_or_without_a_path_is_usable() {
    for issuer in [
        "https://api.fastmail.com",
        "https://example.com/tenant/v2",
        "https://example.com:8443/",
    ] {
        assert!(check_issuer(issuer).is_ok(), "{issuer}");
    }
}

#[test]
fn an_issuer_that_breaks_section_3_1_aborts() {
    for (issuer, why) in [
        ("http://auth.example.com", "not https"),
        ("https://user:pw@auth.example.com", "userinfo"),
        ("https://auth.example.com/?tenant=1", "query"),
        ("https://auth.example.com/#x", "fragment"),
        ("https://auth.example.com/a/../b", ". or .."),
        ("https://auth.example.com/./b", ". or .."),
        ("https://auth.example.com/%7Euser", "unreserved"),
        ("https://auth.example.com/%61", "unreserved"),
        ("not a url", "not a URL"),
    ] {
        let err = check_issuer(issuer).expect_err(issuer).to_string();
        assert!(err.contains(why), "{issuer}: {err}");
    }
}

#[test]
fn a_percent_encoded_reserved_character_in_the_issuer_is_fine() {
    assert!(check_issuer("https://auth.example.com/a%2Fb").is_ok());
}

// §3.2 and §3.4: the metadata

#[test]
fn conforming_metadata_passes() {
    assert_eq!(problems(&metadata()), "");
}

#[test]
fn the_issuer_in_the_metadata_must_be_identical() {
    for other in ["https://auth.example.com/", "https://AUTH.example.com"] {
        let md = OAuthMetadata {
            issuer: other.into(),
            ..metadata()
        };
        assert!(
            matches!(
                check_metadata(&md, ISSUER),
                Err(OAuthError::IssuerMismatch { .. })
            ),
            "{other}"
        );
    }
}

#[test]
fn every_missing_required_property_is_reported() {
    let md = OAuthMetadata {
        scopes_supported: Vec::new(),
        response_types_supported: vec!["token".into()],
        grant_types_supported: vec!["authorization_code".into()],
        token_endpoint_auth_methods_supported: vec!["client_secret_basic".into()],
        code_challenge_methods_supported: vec!["plain".into()],
        authorization_response_iss_parameter_supported: false,
        ..metadata()
    };
    let err = problems(&md);
    for expected in [
        "no scopes_supported",
        "response_types_supported lacks code",
        "grant_types_supported lacks refresh_token",
        "token_endpoint_auth_methods_supported lacks none",
        "code_challenge_methods_supported lacks S256",
        "authorization_response_iss_parameter_supported isn't true",
    ] {
        assert!(err.contains(expected), "{expected} in {err}");
    }
    assert!(!err.contains("lacks authorization_code"), "{err}");
}

#[test]
fn every_endpoint_a_code_or_token_goes_to_must_be_https() {
    let md = OAuthMetadata {
        registration_endpoint: "http://auth.example.com/register".into(),
        authorization_endpoint: "http://auth.example.com/authorize".into(),
        token_endpoint: "http://auth.example.com/token".into(),
        revocation_endpoint: Some("http://auth.example.com/revoke".into()),
        ..metadata()
    };
    let err = problems(&md);
    for property in [
        "registration_endpoint",
        "authorization_endpoint",
        "token_endpoint",
        "revocation_endpoint",
    ] {
        assert!(
            err.contains(&format!("{property} http://")),
            "{property}: {err}"
        );
    }
}

#[test]
fn fastmails_and_stalwarts_metadata_conform() {
    // As each served it on 2026-12-12, trimmed to the properties we read.
    for (issuer, json) in [
        (
            "https://api.fastmail.com",
            r#"{"issuer":"https://api.fastmail.com",
                "registration_endpoint":"https://api.fastmail.com/oauth/register",
                "authorization_endpoint":"https://api.fastmail.com/oauth/authorize",
                "token_endpoint":"https://api.fastmail.com/oauth/refresh",
                "scopes_supported":["urn:ietf:params:oauth:scope:mail","openid","offline_access"],
                "response_types_supported":["code"],
                "grant_types_supported":["authorization_code","refresh_token"],
                "token_endpoint_auth_methods_supported":["none"],
                "code_challenge_methods_supported":["S256"],
                "authorization_response_iss_parameter_supported":true,
                "revocation_endpoint":"https://api.fastmail.com/oauth/revoke",
                "protected_resources":["https://api.fastmail.com/jmap/session",
                    "https://caldav.fastmail.com","imap.fastmail.com"]}"#,
        ),
        (
            "https://mail.example.org",
            r#"{"issuer":"https://mail.example.org",
                "token_endpoint":"https://mail.example.org/auth/token",
                "authorization_endpoint":"https://mail.example.org/login",
                "registration_endpoint":"https://mail.example.org/auth/register",
                "revocation_endpoint":"https://mail.example.org/auth/revoke",
                "grant_types_supported":["authorization_code","refresh_token",
                    "urn:ietf:params:oauth:grant-type:device_code"],
                "response_types_supported":["code"],
                "scopes_supported":["openid","offline_access","urn:ietf:params:oauth:scope:mail"],
                "token_endpoint_auth_methods_supported":["none","client_secret_post"],
                "code_challenge_methods_supported":["S256"],
                "authorization_response_iss_parameter_supported":true,
                "protected_resources":["https://mail.example.org","mail.example.org"]}"#,
        ),
    ] {
        let md: OAuthMetadata = serde_json::from_str(json).expect(issuer);
        check_metadata(&md, issuer).expect(issuer);
    }
}

// §5.2 and §7.1: the resource indicator, and where a token may go

fn listing(entries: &[&str]) -> OAuthMetadata {
    OAuthMetadata {
        protected_resources: Some(entries.iter().map(|e| e.to_string()).collect()),
        ..metadata()
    }
}

#[test]
fn the_resource_is_the_protected_resources_entry_that_matches() {
    let md = listing(&[
        "https://api.example.com/jmap/session",
        "https://caldav.example.com",
        "imap.example.com",
    ]);
    assert_eq!(
        resource_indicator(&md, "https://api.example.com/jmap/session").unwrap(),
        "https://api.example.com/jmap/session"
    );
    assert_eq!(
        resource_indicator(&md, "https://caldav.example.com/.well-known/caldav").unwrap(),
        "https://caldav.example.com"
    );
}

#[test]
fn the_longest_matching_entry_wins() {
    let md = listing(&["https://example.com", "https://example.com/jmap/"]);
    assert_eq!(
        resource_indicator(&md, "https://example.com/jmap/session").unwrap(),
        "https://example.com/jmap/"
    );
}

#[test]
fn counterfeit_urls_match_no_entry() {
    // The draft's own examples (§5.2).
    let md = listing(&["https://api.example.com", "https://example.com/dav"]);
    for url in [
        "https://api.example.com.attacker.net/jmap/session",
        "https://api.example.com:8443/jmap/session",
        "https://api.example.com@attacker.net/",
        "https://example.com/davenport",
        "http://api.example.com/jmap/session",
    ] {
        let err = resource_indicator(&md, url).expect_err(url).to_string();
        assert!(err.contains("protected_resources"), "{url}: {err}");
    }
}

#[test]
fn host_case_and_default_ports_still_match() {
    let md = listing(&["https://API.example.com:443"]);
    assert!(resource_indicator(&md, "https://api.example.com/jmap/session").is_ok());
}

#[test]
fn without_protected_resources_only_the_issuers_host_may_get_tokens() {
    let md = metadata();
    assert_eq!(
        resource_indicator(&md, "https://auth.example.com/jmap/session?x=1#y").unwrap(),
        "https://auth.example.com/jmap/session",
        "the location without query or fragment"
    );
    for url in [
        "https://jmap.example.com/session",
        "https://auth.example.com.evil.net/session",
        "http://auth.example.com/session",
    ] {
        assert!(resource_indicator(&md, url).is_err(), "{url}");
    }
}

#[test]
fn without_protected_resources_an_ip_address_never_gets_tokens() {
    let md = OAuthMetadata {
        issuer: "https://192.0.2.1".into(),
        ..metadata()
    };
    assert!(resource_indicator(&md, "https://192.0.2.1/jmap/session").is_err());
}

// §4.2: the redirect URI to register

#[test]
fn a_loopback_redirect_uri_is_registered_without_its_port() {
    assert_eq!(
        registered_redirect_uri("http://127.0.0.1:49152/callback"),
        "http://127.0.0.1/callback"
    );
    assert_eq!(
        registered_redirect_uri("http://[::1]:49152/callback"),
        "http://[::1]/callback"
    );
}

#[test]
fn a_private_use_redirect_uri_is_registered_as_it_is() {
    assert_eq!(
        registered_redirect_uri("com.neverlight.mail://callback"),
        "com.neverlight.mail://callback"
    );
}

// §4.1, §4.4, §5.1: scopes

#[test]
fn offline_access_is_asked_for_when_the_server_lists_it() {
    let mut md = metadata();
    assert_eq!(
        Scopes::for_server(&md, ScopeRequest::required(MAIL)).requested(),
        MAIL
    );
    assert!(!Scopes::for_server(&md, ScopeRequest::required(MAIL)).wants_consent());

    md.scopes_supported.push("offline_access".into());
    let scopes = Scopes::for_server(&md, ScopeRequest::required(MAIL));
    assert_eq!(scopes.requested(), format!("{MAIL} offline_access"));
    assert!(scopes.wants_consent(), "prompt=consent with offline_access");
}

#[test]
fn the_registered_scope_wins() {
    let mut md = metadata();
    md.scopes_supported.push("offline_access".into());
    let scopes = Scopes::for_server(&md, ScopeRequest::required(MAIL));

    let kept = scopes.clone().registered(None).unwrap();
    assert_eq!(kept, scopes, "no scope in the response: as asked");

    let dropped = scopes.clone().registered(Some(MAIL)).unwrap();
    assert_eq!(dropped.requested(), MAIL, "offline_access not registered");
    assert!(!dropped.wants_consent());

    let err = scopes
        .registered(Some("offline_access"))
        .expect_err("no mail scope");
    assert!(err.to_string().contains(MAIL), "{err}");
}

#[test]
fn optional_scopes_are_asked_for_once_after_the_required() {
    let md = metadata();
    let scopes = Scopes::for_server(
        &md,
        ScopeRequest {
            required: MAIL,
            optional: "b a b offline_access",
        },
    );
    assert_eq!(scopes.requested(), format!("{MAIL} b a"));
    assert_eq!(scopes.optional(), "b a");
    let fewer = scopes.without_optional().expect("had optional scopes");
    assert_eq!(fewer.requested(), MAIL);
    assert!(fewer.without_optional().is_none(), "nothing left to drop");
}
