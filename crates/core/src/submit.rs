//! Sending identities (RFC 8621 §6): fetch them, and choose the From address
//! and the identity that permits it. Sending itself is `drafts::send`: every
//! message is a draft first (#10).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::engine::client::{JmapClient, JmapError};

/// A sender identity from Identity/get.
///
/// Field mapping: JMAP uses camelCase (`mayDelete`), we use snake_case.
/// Parsing is manual rather than serde rename to keep the JSON handling
/// consistent with the rest of the codebase.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Identity {
    pub id: String,
    pub name: String,
    pub email: String,
    /// JMAP field: `mayDelete` (camelCase in JSON).
    pub may_delete: bool,
}

/// Fetch all identities for the account.
///
/// Identities represent sender addresses the user can send from.
pub async fn get_identities(client: &JmapClient) -> Result<Vec<Identity>, JmapError> {
    let call = client.method(
        "Identity/get",
        serde_json::json!({
            "properties": ["id", "name", "email", "mayDelete"],
        }),
        "i0",
    );

    let resp = client.call(vec![call]).await?;

    let list = resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "i0")
        .and_then(|mc| mc.1.get("list"))
        .and_then(|v| v.as_array())
        .ok_or_else(|| JmapError::Protocol("Missing list in Identity/get response".into()))?;

    Ok(parse_identities(list))
}

/// The identity to send with and the From address to put on the message.
///
/// A configured address picks its identity (`find_identity_for_address`) and
/// is the From address. With no address configured, the account's own
/// addresses (`own_addresses`: its identities', else who it signed in as)
/// supply the first, sent through the identity that allows it
/// (#128: Cyrus's empty-address identity for the username). `None` when
/// nothing gives an address.
pub fn resolve_sender<'a>(
    identities: &'a [Identity],
    configured: Option<&str>,
    signed_in_as: &[String],
) -> Option<(&'a Identity, String)> {
    match configured.filter(|a| !a.is_empty()) {
        Some(address) => {
            find_identity_for_address(identities, address).map(|id| (id, address.to_string()))
        }
        None => own_addresses(identities, signed_in_as)
            .into_iter()
            .find_map(|address| identity_for_sending(identities, &address).map(|id| (id, address))),
    }
}

/// The addresses the account sends as: its identities with a concrete
/// address (not `*@domain`), else the first name it signed in as
/// (`JmapClient::signed_in_as`) that is an address. Setup offers them as
/// From; a send with no From takes the first.
pub(crate) fn own_addresses(identities: &[Identity], signed_in_as: &[String]) -> Vec<String> {
    sender_choices(&[], identities, signed_in_as)
}

/// `local@domain`, nothing more: no spaces, no wildcard, one `@`.
fn is_address(s: &str) -> bool {
    match s.split_once('@') {
        Some((local, domain)) => {
            !local.is_empty()
                && local != "*"
                && domain.contains('.')
                && !domain.contains('@')
                && !s.contains(char::is_whitespace)
        }
        None => false,
    }
}

/// The identity that allows sending as `address`: an exact match, else a
/// `*@domain` identity for its domain. `None` if no identity covers it.
pub(crate) fn identity_permitting<'a>(
    identities: &'a [Identity],
    address: &str,
) -> Option<&'a Identity> {
    let address = address.trim().to_lowercase();
    if let Some(id) = identities
        .iter()
        .find(|id| id.email.to_lowercase() == address)
    {
        return Some(id);
    }
    let (_, domain) = address.rsplit_once('@')?;
    let wildcard = format!("*@{domain}");
    identities
        .iter()
        .find(|id| id.email.to_lowercase() == wildcard)
}

/// The identity to send as `address` with: one that permits it, else one
/// with no address. Cyrus gives an account in its default domain a single
/// identity with an empty `email` and accepts any From the account may use,
/// leaving the check to submission. That fallback is for sending only:
/// "which addresses are mine" (reply, reply all) stays `identity_permitting`.
pub(crate) fn identity_for_sending<'a>(
    identities: &'a [Identity],
    address: &str,
) -> Option<&'a Identity> {
    identity_permitting(identities, address)
        .or_else(|| identities.iter().find(|id| id.email.trim().is_empty()))
}

/// Find the best identity for a given sender address.
///
/// Matching order:
/// 1. Exact match (`mental@neverlight.com` == `mental@neverlight.com`)
/// 2. Wildcard domain match (`mental@neverlight.com` matches `*@neverlight.com`)
/// 3. Falls back to the first identity if nothing matches
///
/// Returns `None` only when the identity list is empty.
pub(crate) fn find_identity_for_address<'a>(
    identities: &'a [Identity],
    from_address: &str,
) -> Option<&'a Identity> {
    identity_permitting(identities, from_address).or_else(|| identities.first())
}

/// Addresses to offer as From, in order: the configured ones, then the
/// server's identities with a concrete address (not `*@domain`) that aren't
/// already listed, then, if nothing else gave one, the first name the
/// account signed in as that is an address. A `*@domain` identity also allows any typed
/// address in its domain (`identity_permitting`).
pub fn sender_choices(
    configured: &[String],
    identities: &[Identity],
    signed_in_as: &[String],
) -> Vec<String> {
    let mut choices: Vec<String> = Vec::new();
    let concrete = identities
        .iter()
        .map(|id| id.email.as_str())
        .filter(|e| !e.starts_with("*@") && e.contains('@'));
    for address in configured.iter().map(String::as_str).chain(concrete) {
        let address = address.trim();
        if address.is_empty() || choices.iter().any(|c| c.eq_ignore_ascii_case(address)) {
            continue;
        }
        choices.push(address.to_string());
    }
    if choices.is_empty()
        && let Some(name) = signed_in_as
            .iter()
            .map(|n| n.trim())
            .find(|n| is_address(n))
    {
        choices.push(name.to_string());
    }
    choices
}

/// The address to reply from: the first of the original's recipients that
/// an identity allows sending as (exactly or by `*@domain`). `None` when the
/// list doesn't parse or no recipient is one of yours.
pub fn reply_sender(identities: &[Identity], recipients: &str) -> Option<String> {
    crate::engine::address::parse_address_list(recipients)
        .ok()?
        .into_iter()
        .find(|r| identity_permitting(identities, &r.email).is_some())
        .map(|r| r.email)
}

// ---------------------------------------------------------------------------
// Parsing helpers
// ---------------------------------------------------------------------------

fn parse_identities(list: &[Value]) -> Vec<Identity> {
    list.iter()
        .map(|item| Identity {
            id: item
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            name: item
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            email: item
                .get("email")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            may_delete: item
                .get("mayDelete")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        })
        .collect()
}

#[cfg(test)]
mod tests {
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
            let (identity, from) =
                resolve_sender(&ids, configured, &as_("me@other.example")).unwrap();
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
}
