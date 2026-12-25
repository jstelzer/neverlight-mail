//! The policy `secrets` describes, over a keyring and a vault (`Backing`).
//!
//! Two processes can share the keyring and the vault, but not memory. So one
//! that kept a secret in memory notes which stored one it replaced: if that's
//! still the stored one, memory's is newer. If another is stored, someone
//! changed it, and nothing says which of the two is newer.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::{Backing, Held, SecretStore};
use crate::engine::clear_text;
use crate::engine::vault::VaultError;

pub(crate) struct Stored<B: Backing> {
    backing: B,
    memory: Mutex<HashMap<String, InMemory>>,
    /// What the vault or the keyring had when this process last knew.
    seen: Mutex<HashMap<String, Option<String>>>,
    /// Copies of what the config file has or had in clear text: older than
    /// anything stored anywhere.
    file_copies: Mutex<HashMap<String, FromFile>>,
    /// Keys this process has known a newer secret for than the config file's:
    /// that one is never used or stored, even if the newer one is gone.
    outdated: Mutex<HashSet<String>>,
    /// Keys with two secrets, one here and one another process stored, and
    /// nothing to say which is newer: this process uses neither until one is
    /// stored here (a sign-in).
    in_doubt: Mutex<HashSet<String>>,
    /// Secrets the server refused for good, and those they had replaced, that
    /// may still be stored: never used here again.
    dead: Mutex<HashMap<String, HashSet<String>>>,
}

/// Why what's stored couldn't be read.
enum Unread {
    /// It may hold a secret newer than any other.
    Vault(String),
    Keyring(String),
}

impl From<Unread> for String {
    fn from(e: Unread) -> Self {
        match e {
            Unread::Vault(e) => format!("The vault couldn't be read: {e}"),
            Unread::Keyring(e) => e,
        }
    }
}

/// A secret only this process has.
#[derive(Clone)]
pub(super) struct InMemory {
    pub(super) secret: String,
    /// What was stored when this was kept here instead, which it's newer
    /// than. `None`: this process never knew.
    over: Option<Option<String>>,
}

impl InMemory {
    /// Whether another process may have stored something newer than this,
    /// going by what's `stored` now.
    fn may_be_older_than(&self, stored: &Option<String>) -> bool {
        if stored.as_ref() == Some(&self.secret) {
            return false;
        }
        match &self.over {
            Some(over) => stored != over,
            None => stored.is_some(),
        }
    }
}

/// A secret from the config file.
#[derive(Clone)]
pub(super) struct FromFile {
    secret: String,
    /// The config file that still has it, and may stop having it when another
    /// process moves it: used only until then. `None`: this process moved it,
    /// on a host with no keyring, so this is the only copy.
    still_in: Option<PathBuf>,
}

/// What `move_in` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MovedIn {
    Stored,
    HadNewer,
}

fn locked<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<B: Backing> Stored<B> {
    pub(crate) fn new(backing: B) -> Self {
        Self {
            backing,
            memory: Mutex::default(),
            seen: Mutex::default(),
            file_copies: Mutex::default(),
            outdated: Mutex::default(),
            in_doubt: Mutex::default(),
            dead: Mutex::default(),
        }
    }

    pub(super) fn memory(&self) -> MutexGuard<'_, HashMap<String, InMemory>> {
        locked(&self.memory)
    }

    fn in_memory(&self, key: &str) -> Option<InMemory> {
        self.memory().get(key).cloned()
    }

    /// What outlives this run: the vault's, else the keyring's, which it's
    /// newer than.
    ///
    /// An open vault that can't be read is an error, not a reason to ask
    /// the keyring: it may hold an older secret the vault's replaced (#241),
    /// and an old refresh token can cost the sign-in.
    fn look(&self, key: &str) -> Result<Option<String>, Unread> {
        let stored = match self.backing.vault_get(key) {
            Ok(Some(secret)) => Some(secret),
            Ok(None) | Err(VaultError::Shut) => {
                self.backing.keyring_get(key).map_err(Unread::Keyring)?
            }
            Err(e) => return Err(Unread::Vault(e.to_string())),
        };
        locked(&self.seen).insert(key.into(), stored.clone());
        Ok(stored)
    }

    /// Whether `e` says only that this host has no keyring: nothing is stored.
    fn nowhere_to_look(&self, e: &Unread) -> bool {
        matches!(e, Unread::Keyring(_)) && self.backing.keyring_missing()
    }

    /// Whether another process may have stored something newer than `ours`,
    /// going by what's `stored` now.
    fn may_be_newer(&self, key: &str, stored: &Option<String>, ours: &InMemory) -> bool {
        ours.may_be_older_than(stored) && !stored.as_ref().is_some_and(|s| self.is_dead(key, s))
    }

    fn is_dead(&self, key: &str, secret: &str) -> bool {
        locked(&self.dead)
            .get(key)
            .is_some_and(|dead| dead.contains(secret))
    }

    /// `stored`, unless it's dead.
    fn alive(&self, key: &str, stored: Option<String>) -> Option<String> {
        stored.filter(|secret| !self.is_dead(key, secret))
    }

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
            looked => Some(looked?),
        };
        let ours = self.in_memory(key);
        if let (Some(stored), Some(ours)) = (&stored, &ours)
            && self.may_be_newer(key, stored, ours)
        {
            self.doubt(key);
            return Ok(MovedIn::HadNewer);
        }
        if let Some(ours) = ours {
            locked(&self.outdated).insert(key.into());
            self.put(key, &ours.secret);
            self.took_it(key)?;
            return Ok(MovedIn::HadNewer);
        }
        if let Some(stored) = stored.flatten() {
            if stored != secret {
                locked(&self.outdated).insert(key.into());
            }
            return Ok(MovedIn::HadNewer);
        }
        if locked(&self.outdated).contains(key) {
            return Ok(MovedIn::HadNewer);
        }
        self.put(key, secret);
        self.took_it(key)?;
        if let Some(kept) = self.memory().remove(key) {
            // A keyring that turns up later may have a newer one.
            let only_copy = FromFile {
                secret: kept.secret,
                still_in: None,
            };
            locked(&self.file_copies).insert(key.into(), only_copy);
        }
        Ok(MovedIn::Stored)
    }

    /// Another process may have stored a newer one than memory has: that one
    /// stays, and the user is asked to sign in here.
    fn doubt(&self, key: &str) {
        log::warn!("Another copy of the app changed the credential for {key}: sign in again");
        self.memory().remove(key);
        locked(&self.outdated).insert(key.into());
        locked(&self.in_doubt).insert(key.into());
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

    /// The keyring, else the vault if it's open, else memory.
    fn put(&self, key: &str, secret: &str) {
        let keyring = match self.backing.keyring_set(key, secret) {
            Ok(()) => {
                if let Err(e) = self.backing.vault_delete(key) {
                    log::warn!("Couldn't delete the vault's older copy of {key}: {e}");
                }
                self.stored(key, secret);
                return;
            }
            Err(e) => e,
        };
        match self.backing.vault_set(key, secret) {
            Ok(()) => self.stored(key, secret),
            Err(vault) => {
                log::warn!(
                    "Keyring unavailable ({keyring}), and {vault}; the credential for {key} is \
                     kept in memory only, and will be asked for again after a restart"
                );
                let ours = InMemory {
                    secret: secret.into(),
                    over: locked(&self.seen).get(key).cloned(),
                };
                self.memory().insert(key.into(), ours);
            }
        }
    }

    fn stored(&self, key: &str, secret: &str) {
        self.memory().remove(key);
        locked(&self.seen).insert(key.into(), Some(secret.into()));
    }

    /// Discard a refused secret, the keyring's first. If that can't be deleted
    /// now, a vault's stays, though it's dead: it says the keyring's is older
    /// (storing one there deletes the vault's), in the next run too.
    fn discard_dead(&self, key: &str) -> Result<(), String> {
        match self.backing.keyring_delete(key) {
            Err(e) if !self.backing.keyring_missing() => {
                self.memory().remove(key);
                self.decided(key);
                Err(e)
            }
            _ => self.discard(key),
        }
    }

    /// Whatever the config file has is older than what's done here now, and
    /// any doubt is settled.
    fn decided(&self, key: &str) {
        locked(&self.file_copies).remove(key);
        locked(&self.outdated).insert(key.into());
        locked(&self.in_doubt).remove(key);
    }
}

impl<B: Backing> SecretStore for Stored<B> {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        if locked(&self.in_doubt).contains(key) {
            return Ok(None);
        }
        if let Some(ours) = self.in_memory(key) {
            return Ok(Some(ours.secret));
        }
        let stored = self.look(key);
        let copy = locked(&self.file_copies).get(key).cloned();
        let Some(copy) = copy.filter(|_| !locked(&self.outdated).contains(key)) else {
            return Ok(self.alive(key, stored?));
        };
        match &stored {
            Ok(Some(secret)) => {
                if copy.still_in.is_none() || *secret != copy.secret {
                    locked(&self.outdated).insert(key.into());
                }
                return Ok(self.alive(key, stored?));
            }
            Ok(None) => {}
            Err(e) if self.nowhere_to_look(e) => {}
            Err(_) => return Ok(stored?),
        }
        let still_there = |dir: &PathBuf| clear_text::still_has(dir, key, &copy.secret);
        if copy.still_in.as_ref().is_none_or(still_there) {
            return Ok(Some(copy.secret));
        }
        // Another process moved it, perhaps since the look above.
        Ok(self.alive(key, self.look(key)?))
    }

    /// Always succeeds, in memory if nowhere else.
    fn set(&self, key: &str, secret: &str) -> Result<(), String> {
        self.decided(key);
        locked(&self.dead).remove(key);
        self.put(key, secret);
        Ok(())
    }

    fn rotate(&self, key: &str, current: &str, new: &str) -> Result<bool, String> {
        let Some(ours) = self.in_memory(key) else {
            if self.get(key)?.as_deref() != Some(current) {
                return Ok(false);
            }
            self.set(key, new)?;
            return Ok(true);
        };
        if ours.secret != current {
            return Ok(false);
        }
        match self.look(key) {
            Ok(stored) if self.may_be_newer(key, &stored, &ours) => {
                self.doubt(key);
                return Ok(false);
            }
            Ok(_) => {}
            Err(e) if self.nowhere_to_look(&e) => {}
            Err(_) => {
                // It may hold a newer one, so it isn't written either.
                let new = InMemory {
                    secret: new.into(),
                    over: ours.over,
                };
                self.memory().insert(key.into(), new);
                return Ok(true);
            }
        }
        self.set(key, new)?;
        Ok(true)
    }

    fn discard_refused(&self, key: &str, refused: &str) -> Result<(), String> {
        let ours = self.in_memory(key);
        let current = match &ours {
            Some(ours) => Some(ours.secret.clone()),
            None => self.get(key)?,
        };
        if current.as_deref() != Some(refused) {
            return Ok(());
        }
        // Whatever can't be deleted now stays dead, and so does the one it
        // replaced: that would come back once the keyring does.
        let replaced = ours.as_ref().and_then(|ours| ours.over.clone()).flatten();
        locked(&self.dead)
            .entry(key.into())
            .or_default()
            .extend(replaced.into_iter().chain([refused.to_owned()]));
        let Some(ours) = ours else {
            return self.discard_dead(key);
        };
        let ours_is_newest = match self.look(key) {
            Ok(stored) => !self.may_be_newer(key, &stored, &ours),
            Err(e) => self.nowhere_to_look(&e),
        };
        if ours_is_newest {
            return self.discard_dead(key);
        }
        // Another process's may be newer: the next try uses it, once it can be
        // read and if it isn't one of the dead.
        self.memory().remove(key);
        Ok(())
    }

    fn finish_discard(&self, key: &str) -> Result<(), String> {
        if self.in_memory(key).is_some() || !locked(&self.dead).contains_key(key) {
            return Ok(());
        }
        match self.look(key)? {
            Some(stored) if self.is_dead(key, &stored) => self.discard_dead(key),
            _ => Ok(()),
        }
    }

    fn discard(&self, key: &str) -> Result<(), String> {
        self.decided(key);
        self.memory().remove(key);
        let failed: Vec<String> = [
            self.backing.keyring_delete(key),
            self.backing.vault_delete(key).map_err(|e| e.to_string()),
        ]
        .into_iter()
        .filter_map(Result::err)
        .collect();
        if !failed.is_empty() {
            return Err(failed.join("; "));
        }
        locked(&self.dead).remove(key);
        locked(&self.seen).insert(key.into(), None);
        Ok(())
    }

    fn account_exists(&self, key: &str) -> bool {
        self.backing.account_exists(key)
    }

    fn lock_dir(&self) -> Option<PathBuf> {
        self.backing.lock_dir()
    }

    fn held(&self, key: &str) -> Held {
        Held {
            memory: self.in_memory(key),
            from_file: locked(&self.file_copies).get(key).cloned(),
            outdated: locked(&self.outdated).contains(key),
            in_doubt: locked(&self.in_doubt).contains(key),
            dead: locked(&self.dead).get(key).cloned(),
            vault: self.backing.vault_get(key).ok(),
            keyring: self.backing.keyring_get(key).ok(),
        }
    }

    fn put_back(&self, key: &str, stored: &str, held: Held) -> Result<(), String> {
        fn restore<T>(to: &Mutex<HashMap<String, T>>, key: &str, before: Option<T>) {
            match before {
                Some(before) => locked(to).insert(key.into(), before),
                None => locked(to).remove(key),
            };
        }
        fn mark(to: &Mutex<HashSet<String>>, key: &str, before: bool) {
            match before {
                true => locked(to).insert(key.into()),
                false => locked(to).remove(key),
            };
        }
        let backing = &self.backing;
        // One that couldn't be read before is left alone, unless it took
        // the secret being undone.
        let keyring = match (held.keyring, backing.keyring_get(key)) {
            (Some(before), Ok(now)) if before == now => Ok(()),
            (Some(Some(before)), _) => backing.keyring_set(key, &before),
            (Some(None), _) => backing.keyring_delete(key),
            (None, Ok(Some(now))) if now == stored => backing.keyring_delete(key),
            (None, _) => Ok(()),
        };
        let vault = match (held.vault, backing.vault_get(key)) {
            (Some(before), Ok(now)) if before == now => Ok(()),
            (Some(Some(before)), _) => backing.vault_set(key, &before),
            (Some(None), _) => backing.vault_delete(key),
            (None, Ok(Some(now))) if now == stored => backing.vault_delete(key),
            (None, _) => Ok(()),
        };
        restore(&self.memory, key, held.memory);
        restore(&self.file_copies, key, held.from_file);
        restore(&self.dead, key, held.dead);
        mark(&self.outdated, key, held.outdated);
        mark(&self.in_doubt, key, held.in_doubt);
        // Not what was undone; as it is now, if it can be read.
        locked(&self.seen).remove(key);
        let _ = self.look(key);
        keyring.and(vault.map_err(|e| e.to_string()))
    }
}
