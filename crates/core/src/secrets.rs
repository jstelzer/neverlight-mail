//! Where credentials are kept: the OS keyring, else this process's memory.
//! **Never a file, in clear text or otherwise**, whatever fails: a lost
//! credential costs the user a sign-in or a pasted token, which beats a
//! long-lived secret on disk, where other programs and backups can read
//! it. That's stricter than draft-ietf-mailmaint-oauth-public-08 §9, which
//! allows a file where the platform has no protected storage.
//!
//! Two stores, one policy (`Stored`):
//! - `REFRESH_TOKENS`: OAuth refresh tokens, by account id;
//! - `APP_PASSWORDS`: app passwords and API tokens, by `username@server`.
//!
//! Memory is read first: a secret kept there is newer than whatever a
//! keyring that failed and came back still holds (for a refresh token,
//! a superseded one, which a server may answer by revoking the sign-in).
//! Configs from older versions may hold a secret in clear text
//! (`refresh_token_plaintext`, the `plaintext` backend); the first read
//! moves it to the keyring or memory and deletes it from the file.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

use crate::engine::config::{AuthBackend, FileAccountConfig, MultiAccountFileConfig};
use crate::engine::keyring;

/// A place secrets are kept, by key.
pub(crate) trait SecretStore: Sync {
    /// The secret; `None` if there is none (never stored, or discarded).
    /// `Err` if the store can't be read.
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    fn set(&self, key: &str, secret: &str) -> Result<(), String>;
    fn discard(&self, key: &str) -> Result<(), String>;
}

/// OAuth refresh tokens, by account id.
pub(crate) static REFRESH_TOKENS: LazyLock<Stored<RefreshTokens>> =
    LazyLock::new(|| Stored::new(RefreshTokens));

/// App passwords and API tokens, by `keyring::password_key(username, server)`.
pub(crate) static APP_PASSWORDS: LazyLock<Stored<AppPasswords>> =
    LazyLock::new(|| Stored::new(AppPasswords));

/// Store an app password or API token: the keyring, else memory for this
/// run. Never fails, never writes a file.
pub fn store_app_password(username: &str, server: &str, secret: &str) {
    let _ = APP_PASSWORDS.set(&keyring::password_key(username, server), secret);
}

/// The policy above, over a keyring and a config file (`Backing`).
pub(crate) struct Stored<B: Backing> {
    backing: B,
    memory: Mutex<HashMap<String, String>>,
}

/// The OS keyring and the config file, behind a trait so the policy can
/// be tested without either.
pub(crate) trait Backing: Sync {
    fn keyring_get(&self, key: &str) -> Result<Option<String>, String>;
    fn keyring_set(&self, key: &str, secret: &str) -> Result<(), String>;
    fn keyring_delete(&self, key: &str) -> Result<(), String>;
    /// A clear-text copy an older version left in the config file, if any.
    fn legacy_get(&self, key: &str) -> Result<Option<String>, String>;
    /// Delete that copy from the config file.
    fn legacy_clear(&self, key: &str) -> Result<(), String>;
}

impl<B: Backing> Stored<B> {
    pub(crate) fn new(backing: B) -> Self {
        Self {
            backing,
            memory: Mutex::default(),
        }
    }

    fn memory(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<B: Backing> SecretStore for Stored<B> {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        if let Some(token) = self.memory().get(key) {
            return Ok(Some(token.clone()));
        }
        let keyring = self.backing.keyring_get(key);
        if let Ok(Some(token)) = keyring {
            return Ok(Some(token));
        }
        match self.backing.legacy_get(key) {
            Ok(Some(token)) => {
                self.set(key, &token)?;
                Ok(Some(token))
            }
            // Nothing anywhere: signed out, unless the keyring couldn't say.
            _ => keyring,
        }
    }

    /// Always succeeds: the keyring, else memory. A clear-text copy left in
    /// the config file is deleted either way.
    fn set(&self, key: &str, secret: &str) -> Result<(), String> {
        match self.backing.keyring_set(key, secret) {
            Ok(()) => {
                self.memory().remove(key);
            }
            Err(e) => {
                log::warn!(
                    "Keyring unavailable ({e}); the credential for {key} is kept in memory \
                     only, and will be asked for again after a restart"
                );
                self.memory().insert(key.into(), secret.into());
            }
        }
        if let Err(e) = self.backing.legacy_clear(key) {
            log::warn!("Couldn't delete a clear-text credential from the config file: {e}");
        }
        Ok(())
    }

    fn discard(&self, key: &str) -> Result<(), String> {
        self.memory().remove(key);
        let keyring = self.backing.keyring_delete(key);
        let file = self.backing.legacy_clear(key);
        match (keyring, file) {
            (Ok(()), Ok(())) => Ok(()),
            (Err(e), Ok(())) | (Ok(()), Err(e)) => Err(e),
            (Err(k), Err(f)) => Err(format!("{k}; {f}")),
        }
    }
}

/// OAuth refresh tokens: keyring entries by account id; the old clear-text
/// copy was `refresh_token_plaintext`.
pub(crate) struct RefreshTokens;

impl Backing for RefreshTokens {
    fn keyring_get(&self, account_id: &str) -> Result<Option<String>, String> {
        keyring::find(&keyring::refresh_key(account_id))
    }
    fn keyring_set(&self, account_id: &str, token: &str) -> Result<(), String> {
        keyring::set(&keyring::refresh_key(account_id), token)
    }
    fn keyring_delete(&self, account_id: &str) -> Result<(), String> {
        keyring::delete(&keyring::refresh_key(account_id))
    }
    fn legacy_get(&self, account_id: &str) -> Result<Option<String>, String> {
        Ok(load()?.and_then(|m| {
            m.accounts
                .iter()
                .find_map(|a| clear_refresh_token(a, account_id))
        }))
    }
    fn legacy_clear(&self, account_id: &str) -> Result<(), String> {
        rewrite(|a| forget_clear_refresh_token(a, account_id))
    }
}

/// The account's refresh token in clear text, if it's `account_id`'s.
fn clear_refresh_token(a: &FileAccountConfig, account_id: &str) -> Option<String> {
    match &a.auth {
        AuthBackend::OAuth {
            refresh_token_plaintext,
            ..
        } if a.id == account_id => refresh_token_plaintext.clone(),
        _ => None,
    }
}

/// Drop it; whether there was one.
fn forget_clear_refresh_token(a: &mut FileAccountConfig, account_id: &str) -> bool {
    match &mut a.auth {
        AuthBackend::OAuth {
            refresh_token_plaintext: plaintext @ Some(_),
            ..
        } if a.id == account_id => {
            *plaintext = None;
            true
        }
        _ => false,
    }
}

/// App passwords and API tokens: keyring entries by `username@server`; the
/// old clear-text copy was the `plaintext` backend, which becomes `keyring`.
pub(crate) struct AppPasswords;

impl Backing for AppPasswords {
    fn keyring_get(&self, key: &str) -> Result<Option<String>, String> {
        keyring::find(key)
    }
    fn keyring_set(&self, key: &str, secret: &str) -> Result<(), String> {
        keyring::set(key, secret)
    }
    fn keyring_delete(&self, key: &str) -> Result<(), String> {
        keyring::delete(key)
    }
    fn legacy_get(&self, key: &str) -> Result<Option<String>, String> {
        Ok(load()?.and_then(|m| m.accounts.iter().find_map(|a| clear_app_password(a, key))))
    }
    fn legacy_clear(&self, key: &str) -> Result<(), String> {
        rewrite(|a| forget_clear_app_password(a, key))
    }
}

/// The account's app password in clear text, if its key is `key`.
fn clear_app_password(a: &FileAccountConfig, key: &str) -> Option<String> {
    match &a.auth {
        AuthBackend::Plaintext { value }
            if keyring::password_key(&a.username, &a.jmap_url) == key =>
        {
            Some(value.clone())
        }
        _ => None,
    }
}

/// Make it a `keyring` account; whether it was a clear-text one.
fn forget_clear_app_password(a: &mut FileAccountConfig, key: &str) -> bool {
    let clear = clear_app_password(a, key).is_some();
    if clear {
        a.auth = AuthBackend::Keyring;
    }
    clear
}

fn load() -> Result<Option<MultiAccountFileConfig>, String> {
    MultiAccountFileConfig::load()
}

/// Apply `change` to every account; save the file only if it changed one.
fn rewrite(mut change: impl FnMut(&mut FileAccountConfig) -> bool) -> Result<(), String> {
    let Some(mut multi) = load()? else {
        return Ok(());
    };
    let mut changed = false;
    for account in &mut multi.accounts {
        changed |= change(account);
    }
    match changed {
        true => multi.save(),
        false => Ok(()),
    }
}

#[cfg(test)]
#[path = "secrets_tests.rs"]
mod tests;
