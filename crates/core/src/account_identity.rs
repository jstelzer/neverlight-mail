//! Telling whether an account being added is one already configured, by who
//! the server says it is rather than what was typed (#26). Every setup path
//! (core `SetupModel`, COSMIC, TUI, the macOS/iOS app) checks with
//! [`ensure_new`] before it stores a credential.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::engine::config::{
    AccountId, AuthBackend, FileAccountConfig, MultiAccountFileConfig, config_dir, environment,
};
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
pub(crate) fn same_server(a: &str, b: &str) -> bool {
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

/// What an entry says about the mailbox a sign-in opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Known {
    /// It's the account's.
    Same,
    /// The entry has nothing to tell by: only the user can say.
    Unconfirmed,
}

/// Refuse a sign-in to `account` that opens another mailbox: its drafts,
/// outbox and cache would go to, or mix with, someone else's.
///
/// The mail account's id decides; the username may change. An entry saved
/// before identities were recorded has only its username. A browser one's
/// came from the server and can't be edited, so another is another mailbox.
/// A token's was typed and can be edited, so it proves nothing, even if it
/// matches.
pub(crate) fn ensure_same(
    account: &FileAccountConfig,
    identity: &ServerIdentity,
) -> Result<Known, OtherMailbox> {
    let username = account.username.trim();
    let same_name = username.to_lowercase() == identity.username.trim().to_lowercase();
    let known = match (&account.server_identity, &account.auth) {
        (Some(known), _) if known.account_id == identity.account_id => Some(Known::Same),
        (Some(_), _) => None,
        (None, _) if username.is_empty() => Some(Known::Unconfirmed),
        (None, AuthBackend::OAuth { .. }) if same_name => Some(Known::Same),
        (None, AuthBackend::OAuth { .. }) => None,
        (None, _) => Some(Known::Unconfirmed),
    };
    if let Some(known) = known {
        return Ok(known);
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

/// A sign-in to an account that has nothing to tell whose mailbox it
/// should open. Nothing is synced or sent until the user says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unconfirmed {
    pub account_id: AccountId,
    label: String,
    jmap_url: String,
    identity: ServerIdentity,
}

impl Unconfirmed {
    pub(crate) fn new(account: &FileAccountConfig, identity: &ServerIdentity) -> Self {
        Self {
            account_id: account.id.clone(),
            label: account.label.clone(),
            jmap_url: account.jmap_url.clone(),
            identity: identity.clone(),
        }
    }

    /// What to ask, answered with [`confirm`](Self::confirm) or nothing.
    pub fn question(&self) -> String {
        let host = reqwest::Url::parse(&self.jmap_url)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .unwrap_or_else(|| self.jmap_url.clone());
        format!(
            "The sign-in for \u{201c}{}\u{201d} opens {}'s mailbox on {host}. Is that this \
             account? If you're not sure, cancel and add it as a new account: this one's \
             drafts and unsent mail would go to that mailbox.",
            self.label, self.identity.username
        )
    }

    /// Which mailbox the question is about: the same for the same one, however
    /// often it's asked, and another for another, even if the question reads
    /// the same.
    pub fn confirmation_id(&self) -> String {
        let ServerIdentity {
            username,
            account_id,
        } = &self.identity;
        let mut hash = Sha256::new();
        for part in [&self.account_id, &self.jmap_url, username, account_id] {
            hash.update(part.len().to_le_bytes());
            hash.update(part);
        }
        hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }

    /// The user says it's the account's: record it, so the next connect
    /// goes on.
    pub fn confirm(&self) -> Result<(), String> {
        self.confirm_in(&config_dir())
    }

    fn confirm_in(&self, dir: &Path) -> Result<(), String> {
        MultiAccountFileConfig::update_in(dir, |multi| {
            let account = multi.account_mut(&self.account_id)?;
            if account.jmap_url != self.jmap_url {
                return Err("The account changed since; connect again".into());
            }
            ensure_same(account, &self.identity).map_err(|e| e.to_string())?;
            account.server_identity = Some(self.identity.clone());
            Ok(())
        })?;
        forget_unconfirmed(&self.account_id);
        Ok(())
    }
}

/// What the last connect of each account left to ask.
static UNCONFIRMED: LazyLock<Mutex<HashMap<AccountId, Unconfirmed>>> =
    LazyLock::new(Mutex::default);

fn unconfirmed() -> MutexGuard<'static, HashMap<AccountId, Unconfirmed>> {
    UNCONFIRMED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the account's last connect stopped to ask, if it did.
pub(crate) fn to_confirm(account_id: &str) -> Option<Unconfirmed> {
    unconfirmed().get(account_id).cloned()
}

/// The user said yes to the question with `confirmation_id`, which the
/// account's last connect left to ask. A later connect may have found another
/// mailbox: this answer isn't one to that.
pub fn confirm_mailbox(account_id: &str, confirmation_id: &str) -> Result<(), String> {
    confirm_mailbox_in(&config_dir(), account_id, confirmation_id)
}

fn confirm_mailbox_in(dir: &Path, account_id: &str, confirmation_id: &str) -> Result<(), String> {
    match to_confirm(account_id) {
        Some(ask) if ask.confirmation_id() == confirmation_id => ask.confirm_in(dir),
        _ => Err("The account changed since; connect again".into()),
    }
}

/// A connect starts: only what it finds counts.
pub(crate) fn forget_unconfirmed(account_id: &str) {
    unconfirmed().remove(account_id);
}

/// Check who a connect to `jmap_url` says the account is, before anything
/// uses the connection, and record it if the entry doesn't have it. It must
/// be on record to go on: the next connect would have nothing to check.
pub(crate) fn settle(
    dir: &Path,
    account_id: &str,
    jmap_url: &str,
    identity: &ServerIdentity,
) -> Result<(), ConnectError> {
    if environment::is_environment(account_id) {
        return environment::settle(dir, account_id, identity);
    }
    let check = |multi: &MultiAccountFileConfig| {
        let Some(account) = multi.accounts.iter().find(|a| a.id == account_id) else {
            return Err(ConnectError::Removed);
        };
        // Another server can use the same account id.
        if !same_server(&account.jmap_url, jmap_url) {
            return Err(ConnectError::Unchecked(
                "the account's server changed; connect again".into(),
            ));
        }
        if ensure_same(account, identity)? == Known::Unconfirmed {
            let ask = Unconfirmed::new(account, identity);
            unconfirmed().insert(account.id.clone(), ask.clone());
            return Err(ask.into());
        }
        Ok(account.server_identity.clone())
    };
    // Usually it's recorded: look before taking the file's lock.
    let multi = MultiAccountFileConfig::load_in(dir)
        .map_err(ConnectError::Unchecked)?
        .unwrap_or_default();
    let before = check(&multi)?;
    if before.as_ref() == Some(identity) {
        return Ok(());
    }
    let recorded = MultiAccountFileConfig::update_in(dir, |multi| {
        // Again: another app may have changed it since.
        if let Err(e) = check(multi) {
            return Ok(Err(e));
        }
        multi.account_mut(account_id)?.server_identity = Some(identity.clone());
        Ok(Ok(()))
    });
    match (recorded, before) {
        (Ok(checked), _) => checked,
        // The same mailbox under a new name, which can wait.
        (Err(e), Some(_)) => {
            log::warn!("Failed to record the new username of account {account_id}: {e}");
            Ok(())
        }
        (Err(e), None) => Err(ConnectError::Unchecked(e)),
    }
}

#[cfg(test)]
#[path = "account_identity_tests.rs"]
mod tests;
