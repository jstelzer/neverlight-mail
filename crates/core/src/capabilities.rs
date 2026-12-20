//! Which account holds each optional capability a feature needs: the
//! vacation response (#178), Fastmail's Masked Email (#177) and contacts
//! (#179).

use crate::engine::contacts::CAP_CONTACTS;
use crate::engine::folders::TopLevelFolders;
use crate::engine::masked_email::CAP_MASKED_EMAIL;
use crate::engine::vacation::CAP_VACATION;

/// The accounts holding the session's optional capabilities; `None` where
/// no account lists one (a server without it, or a credential that doesn't
/// reach it). A feature is offered only where its account is known, never
/// on `primaryAccounts` alone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CapabilityAccounts {
    pub(crate) vacation: Option<String>,
    pub(crate) masked_email: Option<String>,
    /// Every account listing contacts, the primary one first: on Fastmail
    /// the user's own and the organization's shared address book. Empty
    /// when none does.
    pub(crate) contacts: Vec<String>,
    /// Whether the mail account may have new top-level folders (#331).
    pub(crate) top_level_folders: TopLevelFolders,
}

impl CapabilityAccounts {
    /// From a session's JSON, whose mail account is `mail_account`.
    pub(crate) fn of(json: &serde_json::Value, mail_account: &str) -> Self {
        Self {
            vacation: capability_account(json, CAP_VACATION, mail_account),
            masked_email: capability_account(json, CAP_MASKED_EMAIL, mail_account),
            contacts: every_account(json, CAP_CONTACTS),
            top_level_folders: TopLevelFolders::of(json, mail_account),
        }
    }
}

/// Every account listing `cap`: the session's primary account for it
/// first, then the rest by id, so the order is stable.
fn every_account(json: &serde_json::Value, cap: &str) -> Vec<String> {
    let mut ids: Vec<String> = json
        .get("accounts")
        .and_then(|a| a.as_object())
        .map(|accounts| {
            accounts
                .iter()
                .filter(|(_, a)| {
                    a.get("accountCapabilities")
                        .and_then(|c| c.as_object())
                        .is_some_and(|caps| caps.contains_key(cap))
                })
                .map(|(id, _)| id.clone())
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    let primary = json
        .get("primaryAccounts")
        .and_then(|p| p.get(cap))
        .and_then(|v| v.as_str());
    if let Some(at) = primary.and_then(|p| ids.iter().position(|id| id == p)) {
        let first = ids.remove(at);
        ids.insert(0, first);
    }
    ids
}

/// The account for a capability (the vacation response, Masked Email): the
/// session's primary account for it, else the mail account, if it lists it.
/// `None` when neither does (a server without it, or a credential that
/// doesn't reach it).
fn capability_account(json: &serde_json::Value, cap: &str, mail_account: &str) -> Option<String> {
    let has_it = |id: &str| {
        json.get("accounts")
            .and_then(|a| a.get(id))
            .and_then(|a| a.get("accountCapabilities"))
            .and_then(|c| c.as_object())
            .is_some_and(|caps| caps.contains_key(cap))
    };
    json.get("primaryAccounts")
        .and_then(|p| p.get(cap))
        .and_then(|v| v.as_str())
        .into_iter()
        .chain([mail_account])
        .find(|id| has_it(id))
        .map(str::to_owned)
}
