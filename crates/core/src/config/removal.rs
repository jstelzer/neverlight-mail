//! Removing an account: its entry and credential, then its cached mail.
//! The entry goes first, so cleaning the cache can fail with the account
//! already gone from every list. What's still to clean is kept beside the
//! config (`removed.json`), and the next start finishes it.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use super::account::AccountId;
use super::file::{
    AuthBackend, FileAccountConfig, MultiAccountFileConfig, atomic_write, config_dir, lock_config,
};
use crate::engine::keyring::password_key;
use crate::engine::secrets::{APP_PASSWORDS, REFRESH_TOKENS, SecretStore};
use crate::engine::store::CacheHandle;

const FILE: &str = "removed.json";

/// Remove an account from the config file and delete its stored credential
/// (app password or OAuth refresh token), both this app's own (`home`). Its
/// cached mail is separate: callers go on to [`clean_removed`]. A credential
/// that can't be deleted is logged, not an error: the account is already gone.
pub fn remove_account(account_id: &str) -> Result<FileAccountConfig, String> {
    let removed = remove_entry(&config_dir(), account_id)?;
    let forgotten = match &removed.auth {
        AuthBackend::Keyring | AuthBackend::Plaintext { .. } => {
            let key = password_key(&removed.username, &removed.jmap_url);
            APP_PASSWORDS
                .lock(&key)
                .and_then(|_held_still| APP_PASSWORDS.discard(&key))
        }
        AuthBackend::OAuth { .. } => REFRESH_TOKENS
            .lock(&removed.id)
            .and_then(|_held_still| REFRESH_TOKENS.discard(&removed.id)),
    };
    if let Err(e) = forgotten {
        log::warn!("Removed account {account_id}; its credential stays: {e}");
    }
    Ok(removed)
}

fn remove_entry(dir: &Path, account_id: &str) -> Result<FileAccountConfig, String> {
    MultiAccountFileConfig::update_in(dir, |multi| {
        let removed = multi
            .remove(account_id)
            .ok_or_else(|| format!("Account '{account_id}' not found"))?;
        // Noted first: an entry still there makes the note moot (`pending`).
        let mut ids = noted(dir)?;
        ids.insert(account_id.to_owned());
        note(dir, &ids)?;
        Ok(removed)
    })
}

/// Delete a removed account's cached mail, drafts and outbox. If it fails,
/// the next start tries again ([`finish_removals`]).
pub async fn clean_removed(cache: &CacheHandle, account_id: &str) -> Result<(), String> {
    clean_removed_in(&config_dir(), cache, account_id)
        .await
        .inspect_err(|e| log::warn!("Removed account {account_id}; its mail is still here: {e}"))
}

async fn clean_removed_in(dir: &Path, cache: &CacheHandle, account_id: &str) -> Result<(), String> {
    cache
        .remove_account(account_id.to_owned())
        .await
        .map_err(|e| e.to_string())?;
    let _one_at_a_time = lock_config(dir)?;
    let mut ids = noted(dir)?;
    ids.remove(account_id);
    note(dir, &ids)
}

/// Clean what earlier removals couldn't, at start. How many accounts it
/// still couldn't clean; the next start tries again.
pub async fn finish_removals(cache: &CacheHandle) -> usize {
    finish_removals_in(&config_dir(), cache).await
}

async fn finish_removals_in(dir: &Path, cache: &CacheHandle) -> usize {
    let ids = match pending(dir) {
        Ok(ids) => ids,
        Err(e) => {
            log::warn!("Couldn't read which removed accounts are left to clean: {e}");
            return 0;
        }
    };
    let mut left = 0;
    for id in ids {
        if let Err(e) = clean_removed_in(dir, cache, &id).await {
            log::warn!("A removed account's stored mail is still here: {e}");
            left += 1;
        }
    }
    left
}

/// The removed accounts left to clean. One with an entry wasn't removed:
/// that write failed after the note.
fn pending(dir: &Path) -> Result<BTreeSet<AccountId>, String> {
    if !dir.join(FILE).exists() {
        return Ok(BTreeSet::new());
    }
    let _one_at_a_time = lock_config(dir)?;
    let ids = noted(dir)?;
    let config = MultiAccountFileConfig::load_in(dir)?.unwrap_or_default();
    let gone: BTreeSet<AccountId> = ids
        .iter()
        .filter(|id| !config.accounts.iter().any(|a| a.id == **id))
        .cloned()
        .collect();
    if gone != ids {
        note(dir, &gone)?;
    }
    Ok(gone)
}

fn noted(dir: &Path) -> Result<BTreeSet<AccountId>, String> {
    let path = dir.join(FILE);
    if !path.exists() {
        return Ok(BTreeSet::new());
    }
    let text = fs::read_to_string(&path).map_err(|e| format!("read {FILE}: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("read {FILE}: {e}"))
}

fn note(dir: &Path, ids: &BTreeSet<AccountId>) -> Result<(), String> {
    let path = dir.join(FILE);
    if ids.is_empty() {
        return match fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("clear {FILE}: {e}")),
            _ => Ok(()),
        };
    }
    let json = serde_json::to_string(ids).map_err(|e| e.to_string())?;
    atomic_write(&path, json.as_bytes()).map_err(|e| format!("save {FILE}: {e}"))
}

#[cfg(test)]
#[path = "removal_tests.rs"]
mod tests;
