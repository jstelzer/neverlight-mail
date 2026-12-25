//! Validating the form: a new account's fields, and an edit against the
//! account as stored.

use super::model::SetupModel;
use crate::engine::account_identity::same_server;
use crate::engine::config::{FileAccountConfig, HistorySync, PasswordBackend};

/// An account never moves to another server.
pub(super) const OTHER_SERVER: &str =
    "An account stays on its server; add the one on the other server as a new account";

impl SetupModel {
    /// Validate the current fields. Returns `None` if valid, `Some(error)` if not.
    pub fn validate(&self) -> Option<String> {
        if let Some(e) = validate_jmap_url(&self.jmap_url) {
            return Some(e);
        }
        if self.username.trim().is_empty() {
            return Some("Username is required".into());
        }
        if self.token.is_empty() {
            return Some("API token is required".into());
        }
        if parse_email_list(&self.email).is_empty() {
            return Some("At least one email address is required".into());
        }
        validate_history_sync(self.history_sync)
    }

    /// Edit validation against the account as stored. A token account needs
    /// a username, and a new token when its server or username changes (an
    /// empty token keeps the stored one). An OAuth account's grant is tied to
    /// its server and needs no username or token; typing a token would
    /// silently replace the sign-in, so it is refused.
    pub(super) fn validate_edit(
        &self,
        existing: &FileAccountConfig,
        jmap_url: &str,
        username: &str,
    ) -> Option<String> {
        if let Some(e) = validate_jmap_url(jmap_url) {
            return Some(e);
        }
        match existing.auth {
            PasswordBackend::OAuth { .. } => {
                if !self.token.is_empty() {
                    return Some(
                        "This account signs in through the browser; it has no token".into(),
                    );
                }
                if existing.jmap_url != jmap_url {
                    return Some(
                        "A browser sign-in is tied to its server; remove the account and add it again"
                            .into(),
                    );
                }
                // The sign-in decides who's signed in; the stored name is
                // only what it said (#154).
                if existing.username != username {
                    return Some(
                        "A browser sign-in decides who's signed in; the username can't be changed"
                            .into(),
                    );
                }
            }
            PasswordBackend::Keyring | PasswordBackend::Plaintext { .. } => {
                if username.is_empty() {
                    return Some("Username is required".into());
                }
                // Its drafts and outbox belong to the mailbox it has now, and
                // another server can use the same account id for another.
                if !same_server(&existing.jmap_url, jmap_url) {
                    return Some(OTHER_SERVER.into());
                }
                let creds_changed = existing.jmap_url != jmap_url || existing.username != username;
                if creds_changed && self.token.is_empty() {
                    return Some("Token required when changing server URL or username".into());
                }
            }
        }
        if parse_email_list(&self.email).is_empty() {
            return Some("At least one email address is required".into());
        }
        validate_history_sync(self.history_sync)
    }
}

/// A cap of zero would sync nothing; `None` is the way to say no cap.
fn validate_history_sync(history_sync: HistorySync) -> Option<String> {
    match history_sync {
        HistorySync::On {
            max_per_mailbox: Some(0),
        } => Some("History sync limit must be at least 1".into()),
        _ => None,
    }
}

/// Lightweight JMAP URL sanity check.
pub(super) fn validate_jmap_url(url: &str) -> Option<String> {
    let url = url.trim();
    if url.is_empty() {
        return Some("JMAP session URL is required".into());
    }
    if !url.starts_with("https://") {
        return Some("JMAP URL must start with https://".into());
    }
    if url.len() <= "https://".len() {
        return Some("JMAP URL is incomplete".into());
    }
    None
}

/// Split a comma-separated email string into a list, trimming whitespace
/// and dropping empty entries.
pub fn parse_email_list(input: &str) -> Vec<String> {
    input
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

#[cfg(test)]
#[path = "validate_tests.rs"]
mod tests;
