//! The policy `secrets` describes, over a keyring and a vault (`Backing`).
//!
//! Two processes can share the keyring and the vault, but not memory, and one
//! may have the vault shut. So where a secret is says little about its age: a
//! secret is known to be old only if this process saw it replaced or refused
//! (`dead`). A renewal or a refusal compares what's in each place before it
//! changes it, and leaves any other secret there.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::{Backing, Held, SecretStore};
use crate::engine::clear_text;
use crate::engine::vault::VaultError;

pub(crate) struct Stored<B: Backing> {
    backing: B,
    /// Secrets only this process has.
    memory: Mutex<HashMap<String, String>>,
    /// What the vault and the keyring had when this process last looked.
    seen: Mutex<HashMap<String, Seen>>,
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
    /// Secrets the server refused for good, or that a newer one replaced:
    /// never used here again, wherever one is still stored.
    dead: Mutex<HashMap<String, HashSet<String>>>,
    /// Keys with a refused secret that couldn't be deleted yet.
    to_delete: Mutex<HashSet<String>>,
}

#[derive(Clone, Default)]
struct Seen {
    vault: Option<String>,
    keyring: Option<String>,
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
            to_delete: Mutex::default(),
        }
    }

    pub(super) fn memory(&self) -> MutexGuard<'_, HashMap<String, String>> {
        locked(&self.memory)
    }

    fn in_memory(&self, key: &str) -> Option<String> {
        self.memory().get(key).cloned()
    }

    /// The vault's; `None` also if it's shut.
    ///
    /// An open vault that can't be read is an error, not a reason to ask
    /// the keyring: it may hold an older secret the vault's replaced (#241),
    /// and an old refresh token can cost the sign-in.
    fn in_vault(&self, key: &str) -> Result<Option<String>, Unread> {
        let secret = match self.backing.vault_get(key) {
            Err(VaultError::Shut) => return Ok(None),
            read => read.map_err(|e| Unread::Vault(e.to_string()))?,
        };
        let mut seen = locked(&self.seen);
        seen.entry(key.into())
            .or_default()
            .vault
            .clone_from(&secret);
        Ok(secret)
    }

    fn in_keyring(&self, key: &str) -> Result<Option<String>, Unread> {
        let secret = self.backing.keyring_get(key).map_err(Unread::Keyring)?;
        let mut seen = locked(&self.seen);
        seen.entry(key.into())
            .or_default()
            .keyring
            .clone_from(&secret);
        Ok(secret)
    }

    /// What outlives this run: the vault's, else the keyring's. It may be
    /// dead.
    fn look(&self, key: &str) -> Result<Option<String>, Unread> {
        match self.in_vault(key)? {
            Some(secret) if !self.is_dead(key, &secret) => Ok(Some(secret)),
            _ => self.in_keyring(key),
        }
    }

    /// Whether `e` says only that this host has no keyring: nothing is stored.
    fn nowhere_to_look(&self, e: &Unread) -> bool {
        matches!(e, Unread::Keyring(_)) && self.backing.keyring_missing()
    }

    fn is_dead(&self, key: &str, secret: &str) -> bool {
        locked(&self.dead)
            .get(key)
            .is_some_and(|dead| dead.contains(secret))
    }

    fn bury(&self, key: &str, secrets: impl IntoIterator<Item = String>) {
        locked(&self.dead)
            .entry(key.into())
            .or_default()
            .extend(secrets);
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
        match self.backing.keyring_set(key, secret) {
            Ok(()) => {
                if let Err(e) = self.backing.vault_delete(key) {
                    log::warn!("Couldn't delete the vault's older copy of {key}: {e}");
                }
                self.memory().remove(key);
                locked(&self.seen).entry(key.into()).or_default().keyring = Some(secret.into());
            }
            Err(keyring) => {
                log::warn!("Keyring unavailable ({keyring})");
                self.put_past_keyring(key, secret);
            }
        }
    }

    /// The vault if it's open, else memory.
    fn put_past_keyring(&self, key: &str, secret: &str) {
        match self.backing.vault_set(key, secret) {
            Ok(()) => {
                self.memory().remove(key);
                locked(&self.seen).entry(key.into()).or_default().vault = Some(secret.into());
            }
            Err(vault) => {
                log::warn!(
                    "{vault}; the credential for {key} is kept in memory only, and will be asked \
                     for again after a restart"
                );
                self.memory().insert(key.into(), secret.into());
            }
        }
    }

    /// Delete a dead secret from each place that has one, and nothing else.
    fn delete_dead(&self, key: &str) -> Result<(), String> {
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
        locked(&self.to_delete).remove(key);
        Ok(())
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
            return Ok(Some(ours));
        }
        let stored = self.look(key);
        let copy = locked(&self.file_copies).get(key).cloned();
        let Some(copy) = copy.filter(|copy| {
            !locked(&self.outdated).contains(key) && !self.is_dead(key, &copy.secret)
        }) else {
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

    /// Always succeeds, in memory if nowhere else. It replaces whatever this
    /// process has seen, which may still be stored where it can't be reached.
    fn set(&self, key: &str, secret: &str) -> Result<(), String> {
        self.decided(key);
        let seen = locked(&self.seen).get(key).cloned().unwrap_or_default();
        self.bury(key, [seen.vault, seen.keyring].into_iter().flatten());
        self.bury(key, self.in_memory(key));
        if let Some(dead) = locked(&self.dead).get_mut(key) {
            dead.remove(secret);
        }
        self.put(key, secret);
        Ok(())
    }

    fn rotate(&self, key: &str, current: &str, new: &str) -> Result<bool, String> {
        if self.get(key)?.as_deref() != Some(current) {
            return Ok(false);
        }
        let only_ours = self.in_memory(key).is_some();
        // Another process's, which may be newer.
        let theirs = |stored: Option<String>| self.alive(key, stored).filter(|s| s != current);
        let vault = self.in_vault(key).map(theirs);
        let keyring = match self.in_keyring(key) {
            Err(e) if self.nowhere_to_look(&e) => Ok(None),
            read => read.map(theirs),
        };
        match (vault, keyring) {
            (Ok(None), Ok(None)) => self.put(key, new),
            // The vault can't be read, so it isn't written either.
            (Err(_), _) => {
                self.memory().insert(key.into(), new.into());
            }
            (Ok(Some(_)), _) | (Ok(None), Ok(Some(_))) if only_ours => {
                self.doubt(key);
                return Ok(false);
            }
            // Where `current` was; the keyring's stays as it is.
            (Ok(_), Ok(Some(_)) | Err(_)) => self.put_past_keyring(key, new),
            (Ok(Some(_)), Ok(None)) => return Ok(false),
        }
        self.decided(key);
        if new != current {
            self.bury(key, [current.to_owned()]);
        }
        Ok(true)
    }

    fn discard_refused(&self, key: &str, refused: &str) -> Result<(), String> {
        // Before anything can fail: a try that couldn't delete it must not
        // lead to another with it.
        self.bury(key, [refused.to_owned()]);
        self.memory()
            .retain(|of, secret| of != key || secret != refused);
        locked(&self.to_delete).insert(key.into());
        self.delete_dead(key)
    }

    fn finish_discard(&self, key: &str) -> Result<(), String> {
        if !locked(&self.to_delete).contains(key) {
            return Ok(());
        }
        let _held_still = self.lock(key)?;
        self.delete_dead(key)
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
        locked(&self.seen).remove(key);
        locked(&self.to_delete).remove(key);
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
