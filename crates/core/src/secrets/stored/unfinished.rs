//! What a renewal or a refusal couldn't finish while the keyring, the vault
//! or the credential's lock was unavailable (`finish_discard`).

use super::{Backing, SecretStore, Stored, locked};

/// Whether what a place has `now` was put there since it was last `seen`.
fn put_since(seen: &Option<Option<String>>, now: &Option<String>) -> bool {
    now.is_some() && seen.as_ref().is_some_and(|seen| seen != now)
}

impl<B: Backing> Stored<B> {
    /// Store what only memory has. If a sign-in was stored meanwhile, that one
    /// is used from now on; any other secret stays, and ours goes elsewhere.
    /// If the account was removed, nothing is kept.
    pub(super) fn store_pending(&self, key: &str) -> Result<(), String> {
        let Some(ours) = self.in_memory(key) else {
            return Ok(());
        };
        if !self.account_exists(key) {
            return self.discard(key);
        }
        let seen = locked(&self.seen).get(key).cloned().unwrap_or_default();
        let theirs = |stored| self.alive(key, stored).filter(|s| *s != ours);
        let vault = theirs(self.in_vault(key)?);
        let keyring = match self.in_keyring(key) {
            Err(e) if self.nowhere_to_look(&e) => None,
            read => theirs(read?),
        };
        if put_since(&seen.vault, &vault) || put_since(&seen.keyring, &keyring) {
            self.memory().remove(key);
        } else if vault.is_none() && keyring.is_none() {
            self.put(key, &ours);
        } else if vault.is_none() {
            self.put_past_keyring(key, &ours);
        }
        // Looked at again after the write, as `store_over` does (#306).
        match self.account_exists(key) {
            true => Ok(()),
            false => self.discard(key),
        }
    }

    /// Delete a dead secret from each place that has one, and nothing else.
    pub(super) fn delete_dead(&self, key: &str) -> Result<(), String> {
        let vault = self.in_vault(key).map_err(String::from).and_then(|now| {
            match now.is_some_and(|now| self.is_dead(key, &now)) {
                true => self.backing.vault_delete(key).map_err(|e| e.to_string()),
                false => Ok(()),
            }
        });
        let keyring = match self.in_keyring(key) {
            Err(e) if self.nowhere_to_look(&e) => Ok(()),
            Err(e) => Err(e.into()),
            Ok(now) => match now.is_some_and(|now| self.is_dead(key, &now)) {
                true => self.backing.keyring_delete(key),
                false => Ok(()),
            },
        };
        vault.and(keyring)?;
        locked(&self.unfinished).remove(key);
        Ok(())
    }
}
