//! Moving the clear-text credentials older versions left in the config
//! file (the `plaintext` backend, `refresh_token_plaintext`) to where
//! `secrets` keeps them, and out of the file.
//!
//! All of them at once: the file is never written while it holds one
//! (`check_no_clear_text`), so clearing them one by one, or changing
//! anything else first, is refused. Runs before accounts are resolved, so
//! what a run couldn't finish the next one does.

use std::path::Path;

use crate::engine::config::{AuthBackend, FileAccountConfig, MultiAccountFileConfig, config_dir};
use crate::engine::keyring::password_key;
use crate::engine::secrets::{
    APP_PASSWORDS, Backing, MovedIn, REFRESH_TOKENS, SecretStore, Stored,
};

/// A credential in clear text, as an account's entry has it.
#[derive(Clone, PartialEq, Eq)]
enum ClearText {
    AppPassword { key: String, secret: String },
    RefreshToken { account_id: String, secret: String },
}

impl ClearText {
    fn of(account: &FileAccountConfig) -> Option<Self> {
        match &account.auth {
            AuthBackend::Plaintext { value } => Some(Self::AppPassword {
                key: password_key(&account.username, &account.jmap_url),
                secret: value.clone(),
            }),
            AuthBackend::OAuth {
                refresh_token_plaintext: Some(token),
                ..
            } => Some(Self::RefreshToken {
                account_id: account.id.clone(),
                secret: token.clone(),
            }),
            AuthBackend::OAuth { .. } | AuthBackend::Keyring => None,
        }
    }

    fn clear(auth: &mut AuthBackend) {
        match auth {
            AuthBackend::Plaintext { .. } => *auth = AuthBackend::Keyring,
            AuthBackend::OAuth {
                refresh_token_plaintext,
                ..
            } => *refresh_token_plaintext = None,
            AuthBackend::Keyring => {}
        }
    }

    /// Whether `account` signs in with the stored secret this became.
    fn belongs_to(&self, account: &FileAccountConfig) -> bool {
        match (self, &account.auth) {
            (Self::RefreshToken { account_id, .. }, AuthBackend::OAuth { .. }) => {
                account.id == *account_id
            }
            (
                Self::AppPassword { key, .. },
                AuthBackend::Keyring | AuthBackend::Plaintext { .. },
            ) => password_key(&account.username, &account.jmap_url) == *key,
            _ => false,
        }
    }
}

/// Move every clear-text credential out of this app's config file.
pub(crate) fn move_out() -> Result<(), String> {
    move_out_of(&config_dir(), &APP_PASSWORDS, &REFRESH_TOKENS)
}

fn move_out_of(
    dir: &Path,
    passwords: &Stored<impl Backing>,
    refresh_tokens: &Stored<impl Backing>,
) -> Result<(), String> {
    let config = MultiAccountFileConfig::load_in(dir)?.unwrap_or_default();
    let found: Vec<ClearText> = config.accounts.iter().filter_map(ClearText::of).collect();
    if found.is_empty() {
        return Ok(());
    }
    // Stored first, and outside the file's lock: a keyring may ask the user.
    let mut stored = Vec::new();
    for credential in &found {
        let moved = match credential {
            ClearText::AppPassword { key, secret } => passwords.move_in(key, secret)?,
            ClearText::RefreshToken { account_id, secret } => {
                refresh_tokens.move_in(account_id, secret)?
            }
        };
        if moved == MovedIn::Stored {
            stored.push(credential);
        }
    }
    let unused = MultiAccountFileConfig::update_in(dir, |config| {
        for account in &mut config.accounts {
            // One changed since it was read isn't stored yet: it stays, and
            // stops this write, until the next run.
            if ClearText::of(account).is_some_and(|c| found.contains(&c)) {
                ClearText::clear(&mut account.auth);
            }
        }
        let used = |c: &ClearText| config.accounts.iter().any(|a| c.belongs_to(a));
        Ok(stored.into_iter().filter(|c| !used(c)).collect::<Vec<_>>())
    })?;
    // Its account was removed meanwhile, and its credential with it.
    for credential in unused {
        let discarded = match credential {
            ClearText::AppPassword { key, .. } => passwords.discard(key),
            ClearText::RefreshToken { account_id, .. } => refresh_tokens.discard(account_id),
        };
        if let Err(e) = discarded {
            log::warn!("Couldn't delete a removed account's credential: {e}");
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "clear_text_tests.rs"]
mod tests;
