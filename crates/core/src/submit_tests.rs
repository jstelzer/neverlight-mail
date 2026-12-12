use super::*;

// -- Identity parsing --

#[test]
fn parses_identity_list() {
    let list: Vec<Value> = serde_json::from_value(serde_json::json!([
        {
            "id": "id-1",
            "name": "Jason Stelzer",
            "email": "jason@example.com",
            "mayDelete": false
        },
        {
            "id": "id-2",
            "name": "Jay",
            "email": "jay@neverlight.com",
            "mayDelete": true
        }
    ]))
    .unwrap();

    let identities = parse_identities(&list);
    assert_eq!(identities.len(), 2);
    assert_eq!(identities[0].id, "id-1");
    assert_eq!(identities[0].email, "jason@example.com");
    assert!(!identities[0].may_delete);
    assert_eq!(identities[1].name, "Jay");
    assert!(identities[1].may_delete);
}

#[test]
fn identity_handles_missing_fields() {
    let list: Vec<Value> = serde_json::from_value(serde_json::json!([
        { "id": "id-1" }
    ]))
    .unwrap();

    let identities = parse_identities(&list);
    assert_eq!(identities.len(), 1);
    assert_eq!(identities[0].id, "id-1");
    assert_eq!(identities[0].name, "");
    assert_eq!(identities[0].email, "");
}

// -- Identity matching --

fn as_(name: &str) -> Vec<String> {
    vec![name.to_string()]
}

fn test_identities() -> Vec<Identity> {
    vec![
        Identity {
            id: "id-fm".into(),
            name: "Jason Stelzer".into(),
            email: "jstelzer@fastmail.com".into(),
            may_delete: false,
        },
        Identity {
            id: "id-nl".into(),
            name: "Jason Stelzer".into(),
            email: "*@neverlight.com".into(),
            may_delete: false,
        },
        Identity {
            id: "id-eb".into(),
            name: "Jason Stelzer".into(),
            email: "cynic@elitistbastard.com".into(),
            may_delete: true,
        },
    ]
}

#[test]
fn identity_exact_match() {
    let ids = test_identities();
    let found = find_identity_for_address(&ids, "jstelzer@fastmail.com").unwrap();
    assert_eq!(found.id, "id-fm");
}

#[test]
fn identity_exact_match_case_insensitive() {
    let ids = test_identities();
    let found = find_identity_for_address(&ids, "Jstelzer@Fastmail.COM").unwrap();
    assert_eq!(found.id, "id-fm");
}

#[test]
fn identity_wildcard_domain_match() {
    let ids = test_identities();
    let found = find_identity_for_address(&ids, "mental@neverlight.com").unwrap();
    assert_eq!(found.id, "id-nl");
}

#[test]
fn identity_wildcard_any_localpart() {
    let ids = test_identities();
    let found = find_identity_for_address(&ids, "anything@neverlight.com").unwrap();
    assert_eq!(found.id, "id-nl");
}

#[test]
fn identity_wildcard_case_insensitive() {
    let ids = test_identities();
    let found = find_identity_for_address(&ids, "Mental@Neverlight.COM").unwrap();
    assert_eq!(found.id, "id-nl");
}

#[test]
fn identity_fallback_to_first() {
    let ids = test_identities();
    let found = find_identity_for_address(&ids, "unknown@other.com").unwrap();
    assert_eq!(found.id, "id-fm");
}

#[test]
fn identity_empty_list_returns_none() {
    assert!(find_identity_for_address(&[], "foo@bar.com").is_none());
}

#[test]
fn only_a_matching_identity_permits_an_address() {
    let ids = test_identities();
    assert_eq!(
        identity_permitting(&ids, " Anyone@Neverlight.com ").map(|i| i.id.as_str()),
        Some("id-nl")
    );
    assert_eq!(
        identity_permitting(&ids, "cynic@elitistbastard.com").map(|i| i.id.as_str()),
        Some("id-eb")
    );
    assert!(identity_permitting(&ids, "someone@other.com").is_none());
    assert!(identity_permitting(&ids, "not-an-address").is_none());
}

#[test]
fn an_identity_without_an_address_sends_but_permits_nothing() {
    let mut ids = test_identities();
    assert!(identity_for_sending(&ids, "someone@other.com").is_none());
    ids.push(Identity {
        id: "id-any".into(),
        name: String::new(),
        email: String::new(),
        may_delete: false,
    });
    let sending = |a: &str| identity_for_sending(&ids, a).map(|i| i.id.as_str());
    assert_eq!(sending("someone@other.com"), Some("id-any"));
    // A matching identity still wins.
    assert_eq!(sending("cynic@elitistbastard.com"), Some("id-eb"));
    assert!(identity_permitting(&ids, "someone@other.com").is_none());
}

#[test]
fn sender_choices_list_configured_then_concrete_identities_once() {
    let ids = test_identities();
    let configured = vec![
        "mental@neverlight.com".to_string(),
        "JStelzer@fastmail.com".to_string(),
        " ".to_string(),
    ];
    assert_eq!(
        sender_choices(&configured, &ids, &as_("alice@cyrus.test")),
        [
            "mental@neverlight.com",
            "JStelzer@fastmail.com",
            "cynic@elitistbastard.com"
        ]
    );
    assert_eq!(
        sender_choices(&[], &ids, &as_("alice@cyrus.test")),
        ["jstelzer@fastmail.com", "cynic@elitistbastard.com"]
    );
}

#[test]
fn reply_comes_from_the_recipient_address_that_is_yours() {
    let ids = test_identities();
    assert_eq!(
        reply_sender(
            &ids,
            "Friend <f@other.com>, \"Me, Really\" <random@neverlight.com>"
        )
        .as_deref(),
        Some("random@neverlight.com")
    );
    assert_eq!(reply_sender(&ids, "f@other.com"), None);
    assert_eq!(reply_sender(&ids, "not a list"), None);
}

#[test]
fn sender_is_the_configured_address_with_its_identity() {
    let ids = test_identities();
    let (identity, from) = resolve_sender(&ids, Some("mental@neverlight.com"), &[]).unwrap();
    assert_eq!(identity.id, "id-nl");
    assert_eq!(from, "mental@neverlight.com");
}

#[test]
fn sender_without_configuration_is_the_first_concrete_identity() {
    let mut ids = test_identities();
    ids.rotate_left(1); // wildcard first
    for configured in [None, Some("")] {
        let (identity, from) = resolve_sender(&ids, configured, &as_("me@other.example")).unwrap();
        assert_eq!(identity.id, "id-eb");
        assert_eq!(from, "cynic@elitistbastard.com");
    }
}

#[test]
fn no_sender_without_configuration_or_concrete_identity() {
    let wildcard_only = vec![test_identities().remove(1)];
    assert!(resolve_sender(&wildcard_only, None, &[]).is_none());
    assert!(resolve_sender(&[], None, &as_("alice")).is_none());
}

#[test]
fn sender_falls_back_to_the_signed_in_address() {
    // Cyrus (#128): one identity, no address; the session's username is one.
    let empty = Identity {
        id: "id-empty".into(),
        name: String::new(),
        email: String::new(),
        may_delete: false,
    };
    let ids = vec![empty];
    // Cyrus's session says `alice`; the login is the address.
    let cyrus = vec!["alice".to_string(), "alice@cyrus.test".to_string()];
    let (identity, from) = resolve_sender(&ids, None, &cyrus).unwrap();
    assert_eq!(
        (identity.id.as_str(), from.as_str()),
        ("id-empty", "alice@cyrus.test")
    );
    // The order: configured, then identities, then who it signed in as.
    let mut both = test_identities();
    both.push(ids[0].clone());
    let (_, from) = resolve_sender(&both, None, &cyrus).unwrap();
    assert_eq!(from, "jstelzer@fastmail.com");
    let (_, from) = resolve_sender(&both, Some("x@neverlight.com"), &cyrus).unwrap();
    assert_eq!(from, "x@neverlight.com");
    // A username that isn't an address gives nothing.
    assert!(resolve_sender(&ids, None, &as_("alice")).is_none());
    assert_eq!(
        sender_choices(&[], &ids, &as_("alice@cyrus.test")),
        ["alice@cyrus.test"]
    );
    assert_eq!(own_addresses(&ids, &as_("alice")), Vec::<String>::new());
    assert_eq!(
        own_addresses(&ids, &as_("*@cyrus.test")),
        Vec::<String>::new()
    );
    assert_eq!(own_addresses(&ids, &cyrus), ["alice@cyrus.test"]);
}

// -- From choices (#152) --

fn strings(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn the_last_address_sent_from_leads_then_the_configured_ones() {
    let ids = test_identities();
    let configured = strings(&[
        "jstelzer@fastmail.com",
        "cynic@elitistbastard.com",
        "mental@neverlight.com",
    ]);
    let sent_from = strings(&["mental@neverlight.com", "jason@neverlight.com"]);
    assert_eq!(
        ordered_senders(&sent_from, &configured, &ids, &[]),
        [
            "mental@neverlight.com",
            "jason@neverlight.com",
            "jstelzer@fastmail.com",
            "cynic@elitistbastard.com"
        ]
    );
}

#[test]
fn with_nothing_sent_yet_the_order_is_unchanged() {
    let ids = test_identities();
    let configured = strings(&["jstelzer@fastmail.com", "mental@neverlight.com"]);
    assert_eq!(
        ordered_senders(&[], &configured, &ids, &[]),
        sender_choices(&configured, &ids, &[])
    );
}

#[test]
fn an_address_no_identity_allows_any_more_is_never_the_default() {
    let ids = test_identities();
    let configured = strings(&["jstelzer@fastmail.com"]);
    let sent_from = strings(&["old@gone.example", "Cynic@ElitistBastard.com"]);
    let choices = ordered_senders(&sent_from, &configured, &ids, &[]);
    assert_eq!(
        choices,
        ["Cynic@ElitistBastard.com", "jstelzer@fastmail.com"]
    );
}

#[test]
fn without_identities_the_addresses_sent_from_are_offered_as_they_are() {
    let configured = strings(&["jstelzer@fastmail.com", "mental@neverlight.com"]);
    let sent_from = strings(&["mental@neverlight.com", " ", "jason@neverlight.com"]);
    assert_eq!(
        ordered_senders(&sent_from, &configured, &[], &[]),
        [
            "mental@neverlight.com",
            "jason@neverlight.com",
            "jstelzer@fastmail.com"
        ]
    );
}
