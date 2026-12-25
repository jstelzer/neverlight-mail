//! Moving an older version's clear-text secrets out of the config file
//! (`clear_text`), and using one that couldn't be moved yet.

use std::path::Path;

use super::{Backing, FromFile, MovedIn, Stored, VaultError, locked};

impl<B: Backing> Stored<B> {
    /// Store an older version's copy of a secret, unless there's one here, or
    /// was: that's newer. `Err`: the vault or the keyring can't say (locked:
    /// one read later would lose to this older one), or wouldn't take it, so
    /// the file's copy is the only one that outlives this run. Call it under
    /// `lock`, and undo an `Err` with `put_back`.
    ///
    /// One only memory has is newer too, and is stored; unless another process
    /// may have stored a newer one, which then stays (`in_doubt`).
    pub(crate) fn move_in(&self, key: &str, secret: &str) -> Result<MovedIn, String> {
        let stored = match self.look(key) {
            Err(e) if self.nowhere_to_look(&e) => None,
            looked => looked?,
        };
        if let Some(ours) = self.in_memory(key) {
            locked(&self.outdated).insert(key.into());
            match self.alive(key, stored) {
                Some(stored) if stored != ours => self.doubt(key),
                Some(_) => {
                    self.memory().remove(key);
                }
                None => {
                    self.put(key, &ours);
                    self.took_it(key)?;
                }
            }
            return Ok(MovedIn::HadNewer);
        }
        if let Some(stored) = stored {
            if stored != secret {
                locked(&self.outdated).insert(key.into());
            }
            return Ok(MovedIn::HadNewer);
        }
        if locked(&self.outdated).contains(key) || self.is_dead(key, secret) {
            return Ok(MovedIn::HadNewer);
        }
        self.put(key, secret);
        self.took_it(key)?;
        if let Some(secret) = self.memory().remove(key) {
            // A keyring that turns up later may have a newer one.
            let only_copy = FromFile {
                secret,
                still_in: None,
            };
            locked(&self.file_copies).insert(key.into(), only_copy);
        }
        Ok(MovedIn::Stored)
    }

    /// `Err` if only memory took it, though a keyring or an open vault may
    /// take it later.
    fn took_it(&self, key: &str) -> Result<(), String> {
        let no_vault = || matches!(self.backing.vault_get(key), Err(VaultError::Shut));
        if !self.memory().contains_key(key) || (self.backing.keyring_missing() && no_vault()) {
            return Ok(());
        }
        Err("Neither the keyring nor the vault took the credential".into())
    }

    /// Let this run sign in with a secret the config file in `dir` still has,
    /// unless there's one stored. The next `move_in` doesn't count it as
    /// stored.
    pub(crate) fn use_from_file(&self, dir: &Path, key: &str, secret: &str) {
        let from_file = FromFile {
            secret: secret.into(),
            still_in: Some(dir.to_path_buf()),
        };
        locked(&self.file_copies).insert(key.into(), from_file);
    }

    /// The config file has no clear text any more. What only this process
    /// has of it stays.
    pub(crate) fn none_in_file(&self) {
        locked(&self.file_copies).retain(|_, copy| copy.still_in.is_none());
    }
}
