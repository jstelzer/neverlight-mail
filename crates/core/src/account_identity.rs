//! Telling whether an account being added is one already configured, by who
//! the server says it is rather than what was typed (#26). Every setup path
//! (core `SetupModel`, COSMIC, TUI, the macOS/iOS app) checks with
//! [`ensure_new`] before it stores a credential.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::engine::config::{AuthBackend, FileAccountConfig, MultiAccountFileConfig};
use crate::engine::error::ConnectError;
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
    ) -> Result<Self, ConnectError> {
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

/// A sign-in that opened a mailbox other than the account's own.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "This sign-in opens {opened}'s mailbox, not {expected}'s. Sign in as {expected}, \
     or add {opened} as an account of its own"
)]
pub struct OtherMailbox {
    pub opened: String,
    pub expected: String,
}

/// Refuse a sign-in to `account` that opens another mailbox: its drafts,
/// outbox and cache would go to, or mix with, someone else's.
///
/// The mail account's id decides; the username may change. An entry saved
/// before identities were recorded has only its username: a browser one's
/// came from the server, so it must match if there is one, but a token's
/// was typed and may not be how the server spells it.
pub(crate) fn ensure_same(
    account: &FileAccountConfig,
    identity: &ServerIdentity,
) -> Result<(), OtherMailbox> {
    let username = account.username.trim();
    let same = match (&account.server_identity, &account.auth) {
        (Some(known), _) => known.account_id == identity.account_id,
        (None, AuthBackend::OAuth { .. }) if !username.is_empty() => {
            username.to_lowercase() == identity.username.trim().to_lowercase()
        }
        (None, _) => true,
    };
    if same {
        return Ok(());
    }
    let expected = match &account.server_identity {
        Some(known) if !known.username.trim().is_empty() => &known.username,
        _ if !username.is_empty() => &account.username,
        _ => &account.label,
    };
    Err(OtherMailbox {
        opened: identity.username.clone(),
        expected: expected.clone(),
    })
}

/// Check who a connect says the account is, before anything uses the
/// connection, and record it if the entry doesn't have it (one added before
/// identities were, or a username that changed). An account with no entry
/// (from the environment, or removed meanwhile) has nothing to check.
pub(crate) fn settle(
    dir: &Path,
    account_id: &str,
    identity: &ServerIdentity,
) -> Result<(), ConnectError> {
    // Usually it's recorded: look before taking the file's lock.
    let multi = MultiAccountFileConfig::load_in(dir)
        .map_err(ConnectError::Unchecked)?
        .unwrap_or_default();
    let Some(account) = multi.accounts.iter().find(|a| a.id == account_id) else {
        return Ok(());
    };
    ensure_same(account, identity)?;
    if account.server_identity.as_ref() == Some(identity) {
        return Ok(());
    }
    let recorded = MultiAccountFileConfig::update_in(dir, |multi| {
        let Ok(account) = multi.account_mut(account_id) else {
            return Ok(Ok(()));
        };
        // Again: another app may have recorded it since.
        let same = ensure_same(account, identity);
        if same.is_ok() {
            account.server_identity = Some(identity.clone());
        }
        Ok(same)
    });
    match recorded {
        Ok(same) => Ok(same?),
        Err(e) => {
            log::warn!("Failed to record the server identity of account {account_id}: {e}");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::config::{AccountCapabilities, HistorySync};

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

    fn browser(username: &str, identity: Option<ServerIdentity>) -> FileAccountConfig {
        FileAccountConfig {
            auth: AuthBackend::OAuth {
                issuer: "https://auth.example".into(),
                client_id: "c".into(),
                resource: URL.into(),
                token_endpoint: "https://auth.example/token".into(),
                scope: None,
                refresh_token_plaintext: None,
            },
            ..existing(username, identity)
        }
    }

    #[test]
    fn a_sign_in_must_open_the_accounts_own_mailbox() {
        let (alice, bob) = (identity("alice@x", "u1"), identity("bob@x", "u2"));
        // However it signs in, and whatever the username says.
        for account in [
            existing("bob@x", Some(alice.clone())),
            browser("bob@x", Some(alice.clone())),
        ] {
            let refused = ensure_same(&account, &bob).unwrap_err();
            assert_eq!(refused.expected, "alice@x");
            assert_eq!(refused.opened, "bob@x");
            assert!(ensure_same(&account, &identity("new-name@x", "u1")).is_ok());
        }
    }

    #[test]
    fn an_entry_without_an_identity_goes_by_what_the_server_called_it() {
        let bob = identity("bob@x", "u2");
        assert!(ensure_same(&browser("Bob@x", None), &bob).is_ok());
        assert!(ensure_same(&browser("alice@x", None), &bob).is_err());
        // Nothing to compare, or typed: "bob" may be how bob@x signs in.
        assert!(ensure_same(&browser("", None), &bob).is_ok());
        assert!(ensure_same(&existing("bob", None), &bob).is_ok());
    }

    #[test]
    fn a_connect_records_an_identity_but_never_replaces_the_mailbox() {
        let dir = std::env::temp_dir().join(format!("nlm-settle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let config = MultiAccountFileConfig {
            accounts: vec![existing("alice", None)],
        };
        config.create_in(&dir).expect("config");
        let saved = || {
            let config = MultiAccountFileConfig::load_in(&dir).expect("read");
            config.expect("config").accounts[0].server_identity.clone()
        };
        let alice = identity("alice@x", "u1");

        settle(&dir, "a", &alice).expect("first connect");
        assert_eq!(saved(), Some(alice));
        let renamed = identity("alice2@x", "u1");
        settle(&dir, "a", &renamed).expect("renamed");
        assert_eq!(saved(), Some(renamed.clone()));

        let refused = settle(&dir, "a", &identity("bob@x", "u2")).unwrap_err();
        assert!(matches!(refused, ConnectError::OtherMailbox(_)));
        assert_eq!(
            refused.recovery(),
            crate::engine::error::Recovery::NeedsCredentials
        );
        assert_eq!(saved(), Some(renamed), "still the same mailbox");
        settle(&dir, "env", &identity("bob@x", "u2")).expect("no entry to check");

        std::fs::write(dir.join("config.json"), "{").expect("damage");
        let unread = settle(&dir, "a", &identity("alice@x", "u1")).unwrap_err();
        assert_eq!(
            unread.recovery(),
            crate::engine::error::Recovery::RetryLater,
            "not connected unchecked, but tried again"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
