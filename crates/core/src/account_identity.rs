//! Telling whether an account being added is one already configured, by who
//! the server says it is rather than what was typed (#26). Every setup path
//! (core `SetupModel`, COSMIC, TUI, the macOS/iOS app) checks with
//! [`ensure_new`] before it stores a credential.

use serde::{Deserialize, Serialize};

use crate::engine::config::{FileAccountConfig, MultiAccountFileConfig};
use crate::engine::session::JmapSession;

/// Who the server says an account is, from its JMAP session (RFC 8620 §2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerIdentity {
    /// The session's `username`.
    pub username: String,
    /// The primary mail account's id.
    pub account_id: String,
}

impl ServerIdentity {
    pub fn of(session: &JmapSession) -> Self {
        Self {
            username: session.username.clone(),
            account_id: session.account_id.clone(),
        }
    }

    /// The same, from a connected client: its session's `username` and its
    /// mail account.
    pub fn of_client(client: &crate::engine::client::JmapClient) -> Self {
        Self {
            username: client.signed_in_as().swap_remove(0),
            account_id: client.account_id.clone(),
        }
    }

    /// Open a session with a fresh access token just to see who it is.
    pub async fn fetch_with_token(
        jmap_url: &str,
        access_token: &str,
    ) -> Result<Self, crate::engine::error::ConnectError> {
        let (session, _client) = JmapSession::connect_with_token(jmap_url, access_token).await?;
        Ok(Self::of(&session))
    }
}

/// An account about to be added, as setup knows it.
#[derive(Debug, Clone, Copy)]
pub struct NewAccount<'a> {
    pub jmap_url: &'a str,
    /// As typed; may be empty (OAuth doesn't need one).
    pub username: &'a str,
    /// Known when setup has signed in already (OAuth).
    pub identity: Option<&'a ServerIdentity>,
}

/// Refuse an account that's already configured, naming the existing one.
pub fn ensure_new(accounts: &[FileAccountConfig], new: &NewAccount<'_>) -> Result<(), String> {
    match accounts.iter().find(|a| is_same_account(a, new)) {
        Some(existing) => Err(format!(
            "This account is already set up as \u{201c}{}\u{201d}",
            existing.label
        )),
        None => Ok(()),
    }
}

/// Same server, and the same JMAP account when both identities are known;
/// otherwise any known username matches (typed or from the session, case
/// ignored), for entries saved before identities were recorded.
fn is_same_account(existing: &FileAccountConfig, new: &NewAccount<'_>) -> bool {
    if !same_server(&existing.jmap_url, new.jmap_url) {
        return false;
    }
    if let (Some(theirs), Some(ours)) = (&existing.server_identity, new.identity) {
        return theirs.account_id == ours.account_id;
    }
    let theirs = usernames(&existing.username, existing.server_identity.as_ref());
    usernames(new.username, new.identity).any(|n| theirs.clone().any(|m| m == n))
}

fn usernames<'a>(
    typed: &'a str,
    identity: Option<&'a ServerIdentity>,
) -> impl Iterator<Item = String> + Clone + 'a {
    std::iter::once(typed)
        .chain(identity.map(|i| i.username.as_str()))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
}

/// Session URLs that differ only in case, default port or a trailing `/`.
fn same_server(a: &str, b: &str) -> bool {
    fn normal(url: &str) -> String {
        let url = url.trim();
        match reqwest::Url::parse(url) {
            Ok(u) => format!(
                "{}://{}:{}{}",
                u.scheme(),
                u.host_str().unwrap_or_default(),
                u.port_or_known_default().unwrap_or_default(),
                u.path().trim_end_matches('/')
            ),
            Err(_) => url.trim_end_matches('/').to_lowercase(),
        }
    }
    normal(a) == normal(b)
}

/// Save the identity a connect saw, if the config entry doesn't have it.
/// Fills in entries added before identities were recorded.
pub(crate) fn record(account_id: &str, identity: &ServerIdentity) {
    // Usually it does: look before taking the file's lock on every connect.
    let missing =
        |a: &FileAccountConfig| a.id == account_id && a.server_identity.as_ref() != Some(identity);
    match MultiAccountFileConfig::load() {
        Ok(Some(multi)) if multi.accounts.iter().any(missing) => {}
        _ => return,
    }
    let saved = MultiAccountFileConfig::update(|multi| {
        multi.account_mut(account_id)?.server_identity = Some(identity.clone());
        Ok(())
    });
    if let Err(e) = saved {
        log::warn!("Failed to record the server identity of account {account_id}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::config::{AccountCapabilities, AuthBackend, HistorySync};

    const URL: &str = "https://api.fastmail.com/jmap/session";

    fn existing(username: &str, identity: Option<ServerIdentity>) -> FileAccountConfig {
        FileAccountConfig {
            id: "a".into(),
            label: "Mail".into(),
            jmap_url: URL.into(),
            username: username.into(),
            auth: AuthBackend::Keyring,
            email_addresses: Vec::new(),
            capabilities: AccountCapabilities::default(),
            history_sync: HistorySync::Off,
            server_identity: identity,
        }
    }

    fn identity(username: &str, account_id: &str) -> ServerIdentity {
        ServerIdentity {
            username: username.into(),
            account_id: account_id.into(),
        }
    }

    fn new<'a>(url: &'a str, username: &'a str, id: Option<&'a ServerIdentity>) -> NewAccount<'a> {
        NewAccount {
            jmap_url: url,
            username,
            identity: id,
        }
    }

    #[test]
    fn the_same_jmap_account_is_refused_whatever_was_typed() {
        let me = identity("me@fastmail.com", "u1");
        let accounts = [existing("", Some(me.clone()))];
        let err = ensure_new(&accounts, &new(URL, "someone else", Some(&me))).unwrap_err();
        assert!(err.contains("\u{201c}Mail\u{201d}"), "{err}");
    }

    #[test]
    fn another_jmap_account_on_the_same_server_is_new() {
        let accounts = [existing(
            "me@fastmail.com",
            Some(identity("me@fastmail.com", "u1")),
        )];
        let other = identity("me@fastmail.com", "u2");
        assert!(ensure_new(&accounts, &new(URL, "me@fastmail.com", Some(&other))).is_ok());
    }

    #[test]
    fn without_identities_any_known_username_matches_ignoring_case() {
        // #26: the old entry had no username but a recorded identity.
        let accounts = [existing("", Some(identity("Me@Fastmail.com", "u1")))];
        assert!(ensure_new(&accounts, &new(URL, " me@fastmail.com ", None)).is_err());

        let accounts = [existing("me@fastmail.com", None)];
        assert!(ensure_new(&accounts, &new(URL, "ME@fastmail.com", None)).is_err());
        let me = identity("me@fastmail.com", "u1");
        assert!(ensure_new(&accounts, &new(URL, "", Some(&me))).is_err());
    }

    #[test]
    fn empty_usernames_never_match() {
        let accounts = [existing("", None)];
        assert!(ensure_new(&accounts, &new(URL, "", None)).is_ok());
    }

    #[test]
    fn the_server_is_compared_normalized() {
        let accounts = [existing("me@fastmail.com", None)];
        for url in [
            "https://API.fastmail.com/jmap/session/",
            "https://api.fastmail.com:443/jmap/session",
            " https://api.fastmail.com/jmap/session ",
        ] {
            assert!(
                ensure_new(&accounts, &new(url, "me@fastmail.com", None)).is_err(),
                "{url}"
            );
        }
        let elsewhere = "https://mail.example.com/jmap/session";
        assert!(ensure_new(&accounts, &new(elsewhere, "me@fastmail.com", None)).is_ok());
    }
}
