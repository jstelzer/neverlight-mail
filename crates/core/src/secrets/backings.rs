//! The keyring and the vault, as each kind of credential is kept in them.

use std::path::{Path, PathBuf};

use super::{Backing, BareGrant, IssuedTo};
use crate::engine::config::{AuthBackend, MultiAccountFileConfig, config_dir};
use crate::engine::keyring;
use crate::engine::vault::{VAULT, VaultError};

/// OAuth refresh tokens: keyring entries by account id.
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
    fn vault_get(&self, account_id: &str) -> Result<Option<String>, VaultError> {
        VAULT.get(&keyring::refresh_key(account_id))
    }
    fn vault_set(&self, account_id: &str, token: &str) -> Result<(), VaultError> {
        VAULT.set(&keyring::refresh_key(account_id), token)
    }
    fn vault_delete(&self, account_id: &str) -> Result<(), VaultError> {
        VAULT.delete(&keyring::refresh_key(account_id))
    }
    fn bare_grant(&self, account_id: &str) -> Result<BareGrant, String> {
        bare_grant_in(&config_dir(), account_id)
    }
    fn vault_hidden(&self) -> bool {
        VAULT.exists() && matches!(VAULT.get(""), Err(VaultError::Shut))
    }
    /// In the config file, unless it can't say (none, or unreadable).
    fn account_exists(&self, account_id: &str) -> bool {
        match MultiAccountFileConfig::load() {
            Ok(Some(config)) => config.accounts.iter().any(|a| a.id == account_id),
            Ok(None) | Err(_) => true,
        }
    }
    /// Every copy of this app on this machine reads the same keyring entry.
    fn lock_dir(&self) -> Option<PathBuf> {
        Some(config_dir())
    }
}

/// The grant `config.json` in `dir` has for the account, if a token without
/// one may go with it.
pub(crate) fn bare_grant_in(dir: &Path, account_id: &str) -> Result<BareGrant, String> {
    let config = MultiAccountFileConfig::load_in(dir)?.unwrap_or_default();
    let account = config.accounts.into_iter().find(|a| a.id == account_id);
    Ok(match account.map(|a| a.auth) {
        Some(AuthBackend::OAuth {
            client_id,
            resource,
            token_endpoint,
            scope,
            tokens_carry_grant: false,
            ..
        }) => BareGrant::Saved(IssuedTo {
            token_endpoint,
            client_id,
            resource,
            scope,
        }),
        _ => BareGrant::Unknown,
    })
}

/// App passwords and API tokens: keyring entries by `username@server`.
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
    fn vault_get(&self, key: &str) -> Result<Option<String>, VaultError> {
        VAULT.get(key)
    }
    fn vault_set(&self, key: &str, secret: &str) -> Result<(), VaultError> {
        VAULT.set(key, secret)
    }
    fn vault_delete(&self, key: &str) -> Result<(), VaultError> {
        VAULT.delete(key)
    }
    /// Every copy of this app on this machine reads the same keyring entry.
    fn lock_dir(&self) -> Option<PathBuf> {
        Some(config_dir())
    }
}
