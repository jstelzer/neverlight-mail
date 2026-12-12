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

/// From addresses in the order to offer them; the first is a new message's
/// From (#152). The addresses the account has sent from (`sent_from`, most
/// recent first, `CacheHandle::sent_from`) lead, then [`sender_choices`].
/// A sent-from address no identity allows any more is left out, so it's
/// never the default; with no identities known (a frontend that hasn't
/// fetched them), they're offered as they are, since they were sent from.
pub fn ordered_senders(
    sent_from: &[String],
    configured: &[String],
    identities: &[Identity],
    signed_in_as: &[String],
) -> Vec<String> {
    let allowed = |a: &str| identities.is_empty() || identity_for_sending(identities, a).is_some();
    let mut choices: Vec<String> = Vec::new();
    let recent = sent_from.iter().map(|a| a.trim()).filter(|a| allowed(a));
    let rest = sender_choices(configured, identities, signed_in_as);
    for address in recent.map(str::to_string).chain(rest) {
        if address.is_empty() || choices.iter().any(|c| c.eq_ignore_ascii_case(&address)) {
            continue;
        }
        choices.push(address);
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
#[path = "submit_tests.rs"]
mod tests;
