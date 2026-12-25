//! Where credentials are kept: the OS keyring; else the vault, a file
//! encrypted under a passphrase, if this run opened one (`vault.rs`, #151:
//! a host with no keyring); else this process's memory. **Never a file in
//! clear text**, whatever fails: a lost credential costs the user a
//! sign-in or a pasted token, which beats a long-lived secret on disk,
//! where other programs and backups can read it. That's stricter than
//! draft-ietf-mailmaint-oauth-public-08 §9, which allows a file where the
//! platform has no protected storage.
//!
//! A secret is kept in one place at a time: one the keyring takes is
//! deleted from the vault, and one the vault takes from memory.
//!
//! Two stores, one policy (`Stored`):
//! - `REFRESH_TOKENS`: OAuth refresh tokens, by account id;
//! - `APP_PASSWORDS`: app passwords and API tokens, by `username@server`.
//!
//! Memory is read first, then the vault: a secret kept there is newer than
//! whatever a keyring that failed and came back still holds (for a refresh token,
//! a superseded one, which a server may answer by revoking the sign-in).
//! Configs from older versions may hold a secret in clear text
//! (`refresh_token_plaintext`, the `plaintext` backend); `clear_text` moves
//! it here before accounts are resolved, and out of the file.

use std::collections::{HashMap, HashSet};
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::engine::clear_text;
use crate::engine::config::open_lock_file;
use crate::engine::keyring;
use crate::engine::vault::{VAULT, VaultError};

mod backings;

pub(crate) use backings::{AppPasswords, RefreshTokens};

/// A place secrets are kept, by key.
pub(crate) trait SecretStore: Sync {
    /// The secret; `None` if there is none (never stored, or discarded).
    /// `Err` if the store can't be read.
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    fn set(&self, key: &str, secret: &str) -> Result<(), String>;
    fn discard(&self, key: &str) -> Result<(), String>;
    /// Whether the account `key` names is still set up: `false` only if it
    /// was removed, here or by another process (#306).
    fn account_exists(&self, _key: &str) -> bool {
        true
    }
    /// Where processes sharing this store take turns changing a secret
    /// (#174: two copies of an app renewing one account's refresh token); `None` if
    /// only this process uses it.
    fn lock_dir(&self) -> Option<PathBuf> {
        None
    }

    /// Hold `key`'s secret still while it's read and then changed: a
    /// sign-in, a renewal's store, a removal and the move out of the config
    /// file each take this. Never held over a network request (the renewal's
    /// own lock is, `oauth_refresh`). Taken before the config file's lock,
    /// never inside it, and never twice.
    fn lock(&self, key: &str) -> Result<Option<File>, String> {
        self.lock_dir().map(|dir| lock_secret(dir, key)).transpose()
    }

    /// Everything kept for `key` now, for `put_back`.
    fn held(&self, key: &str) -> Held {
        Held {
            keyring: self.get(key).ok(),
            ..Held::default()
        }
    }

    /// Undo storing `stored` for `key`, under the same `lock`: what was
    /// `held` before is back, where it was.
    fn put_back(&self, key: &str, _stored: &str, held: Held) -> Result<(), String> {
        match held.keyring.flatten() {
            Some(secret) => self.set(key, &secret),
            None => self.discard(key),
        }
    }
}

/// A secret in each place it can be. `None`: that place couldn't be read.
#[derive(Default)]
pub(crate) struct Held {
    memory: Option<String>,
    from_file: Option<FromFile>,
    in_doubt: bool,
    vault: Option<Option<String>>,
    keyring: Option<Option<String>>,
}

/// A keyring may be asking the user something in the process holding it.
const LOCK_WAIT: Duration = Duration::from_secs(30);

fn lock_secret(dir: PathBuf, key: &str) -> Result<File, String> {
    let fail = |e: std::io::Error| format!("Couldn't lock the credential: {e}");
    // Hashed: a key can hold a username and a server.
    let name: String = Sha256::digest(key.as_bytes())[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let file = open_lock_file(&dir.join(format!("credential-{name}.lock"))).map_err(fail)?;
    let give_up_at = Instant::now() + LOCK_WAIT;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if Instant::now() < give_up_at => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(TryLockError::WouldBlock) => {
                return Err(
                    "Another copy of the app is changing this credential; try again".into(),
                );
            }
            Err(TryLockError::Error(e)) => return Err(fail(e)),
        }
    }
}

/// Store `secret`, then run `save`, which puts it to use in the config
/// file. If that fails, what was stored before is back, exactly: nobody
/// else can have changed it meanwhile.
pub(crate) fn store_for<T>(
    store: &dyn SecretStore,
    key: &str,
    secret: &str,
    save: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let _held_still = store.lock(key)?;
    let before = store.held(key);
    store.set(key, secret)?;
    save().inspect_err(|_| {
        if let Err(e) = store.put_back(key, secret, before) {
            log::warn!("Couldn't put the credential back as it was: {e}");
        }
    })
}

/// OAuth refresh tokens, by account id.
pub(crate) static REFRESH_TOKENS: LazyLock<Stored<RefreshTokens>> =
    LazyLock::new(|| Stored::new(RefreshTokens));

/// App passwords and API tokens, by `keyring::password_key(username, server)`.
pub(crate) static APP_PASSWORDS: LazyLock<Stored<AppPasswords>> =
    LazyLock::new(|| Stored::new(AppPasswords));

/// Store an app password or API token: the keyring, else memory for this
/// run; never a file. `Err`, with nothing stored, if another copy of the app
/// is changing it: storing anyway could be undone by it, or undo it.
pub fn store_app_password(username: &str, server: &str, secret: &str) -> Result<(), String> {
    let key = keyring::password_key(username, server);
    store_for(&*APP_PASSWORDS, &key, secret, || Ok(()))
}

/// Where this host can keep credentials, which decides what a frontend
/// that can ask for a passphrase (the TUI) asks at start (#151).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Storage {
    /// The keyring works and there's no vault: nothing to ask.
    Keyring,
    /// There's a vault: ask for its passphrase (`open_vault`), else what it
    /// holds can't be read this run.
    Vault,
    /// No keyring and no vault: offer to make one (`create_vault`), else
    /// credentials are kept in memory and asked for again next run.
    Memory,
}

/// Where this host can keep credentials.
pub fn storage() -> Storage {
    match (VAULT.exists(), keyring::works()) {
        (true, _) => Storage::Vault,
        (false, true) => Storage::Keyring,
        (false, false) => Storage::Memory,
    }
}

/// Open the vault for this run. Slow on purpose (scrypt, about a second).
pub fn open_vault(passphrase: String) -> Result<(), VaultError> {
    VAULT.open(passphrase.into())
}

/// Make a vault under `passphrase` and open it. What memory holds moves
/// in only as it's stored again; a frontend asks before signing in.
pub fn create_vault(passphrase: String) -> Result<(), VaultError> {
    VAULT.create(passphrase.into())
}

/// The policy above, over a keyring and a vault (`Backing`).
pub(crate) struct Stored<B: Backing> {
    backing: B,
    memory: Mutex<HashMap<String, String>>,
    /// Copies of what the config file has or had in clear text: older than
    /// anything stored anywhere.
    file_copies: Mutex<HashMap<String, FromFile>>,
    /// Keys with two secrets, one here and one another process stored, and
    /// nothing to say which is newer: neither is used here (`move_in`).
    in_doubt: Mutex<HashSet<String>>,
}

/// A secret from the config file.
#[derive(Clone)]
struct FromFile {
    secret: String,
    /// The config file that still has it, and may stop having it when another
    /// process moves it: used only until then. `None`: this process moved it,
    /// on a host with no keyring, so this is the only copy.
    still_in: Option<PathBuf>,
}

/// The OS keyring and the vault, behind a trait so the policy can be tested
/// without them.
pub(crate) trait Backing: Sync {
    fn keyring_get(&self, key: &str) -> Result<Option<String>, String>;
    fn keyring_set(&self, key: &str, secret: &str) -> Result<(), String>;
    fn keyring_delete(&self, key: &str) -> Result<(), String>;
    /// Whether there's no keyring at all, rather than one that can't be
    /// read now.
    fn keyring_missing(&self) -> bool {
        keyring::missing()
    }
    /// `Err(VaultError::Shut)` when this run hasn't opened the vault.
    fn vault_get(&self, key: &str) -> Result<Option<String>, VaultError>;
    fn vault_set(&self, key: &str, secret: &str) -> Result<(), VaultError>;
    /// A shut vault is no error: nothing in it is reachable this run.
    fn vault_delete(&self, key: &str) -> Result<(), VaultError>;
    /// As `SecretStore::account_exists`.
    fn account_exists(&self, _key: &str) -> bool {
        true
    }
    /// As `SecretStore::lock_dir`.
    fn lock_dir(&self) -> Option<PathBuf> {
        None
    }
}

impl<B: Backing> Stored<B> {
    pub(crate) fn new(backing: B) -> Self {
        Self {
            backing,
            memory: Mutex::default(),
            file_copies: Mutex::default(),
            in_doubt: Mutex::default(),
        }
    }

    fn file_copies(&self) -> std::sync::MutexGuard<'_, HashMap<String, FromFile>> {
        self.file_copies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn memory(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn in_doubt(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.in_doubt.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What memory or the vault holds: newer than the keyring's.
    ///
    /// An open vault that can't be read is an error, not a reason to ask
    /// the keyring: it may hold an older secret the vault's replaced (#241),
    /// and an old refresh token can cost the sign-in.
    fn newer_than_keyring(&self, key: &str) -> Result<Option<String>, String> {
        if let Some(secret) = self.memory().get(key) {
            return Ok(Some(secret.clone()));
        }
        match self.backing.vault_get(key) {
            Ok(secret) => Ok(secret),
            Err(VaultError::Shut) => Ok(None),
            Err(e) => Err(format!("The vault couldn't be read: {e}")),
        }
    }

    /// Store an older version's copy of a secret, unless there's one here:
    /// that's newer. `Err`: the vault or the keyring can't say (locked: one
    /// read later would lose to this older one), or wouldn't take it, so the
    /// file's copy is the only one that outlives this run. Call it under
    /// `lock`, and undo an `Err` with `put_back`.
    ///
    /// One only memory has is newer too, and is stored. But if another
    /// process stored a different one meanwhile, nothing says which of those
    /// two is newer: the stored one stays, and this run uses neither, so the
    /// user is asked to sign in.
    pub(crate) fn move_in(&self, key: &str, secret: &str) -> Result<MovedIn, String> {
        let in_memory = self.memory().get(key).cloned();
        match (self.stored_to_last(key)?, in_memory) {
            (Some(stored), Some(ours)) if stored != ours => {
                log::warn!(
                    "Another copy of the app changed the credential for {key}: sign in again"
                );
                self.memory().remove(key);
                self.in_doubt().insert(key.into());
                Ok(MovedIn::HadNewer)
            }
            (Some(_), _) => {
                self.memory().remove(key);
                Ok(MovedIn::HadNewer)
            }
            (None, Some(ours)) => {
                self.set(key, &ours)?;
                self.took_it(key)?;
                Ok(MovedIn::HadNewer)
            }
            (None, None) => {
                self.set(key, secret)?;
                self.took_it(key)?;
                if let Some(secret) = self.memory().remove(key) {
                    // A keyring that turns up later may have a newer one.
                    let only_copy = FromFile {
                        secret,
                        still_in: None,
                    };
                    self.file_copies().insert(key.into(), only_copy);
                }
                Ok(MovedIn::Stored)
            }
        }
    }

    /// What outlives this run: the vault's, else the keyring's. `None` also
    /// on a host with no keyring.
    fn stored_to_last(&self, key: &str) -> Result<Option<String>, String> {
        match self.backing.vault_get(key) {
            Ok(Some(secret)) => return Ok(Some(secret)),
            Ok(None) | Err(VaultError::Shut) => {}
            Err(e) => return Err(format!("The vault couldn't be read: {e}")),
        }
        match self.backing.keyring_get(key) {
            Err(_) if self.backing.keyring_missing() => Ok(None),
            stored => stored,
        }
    }

    /// `Err` if only memory took it, though a keyring may take it later.
    fn took_it(&self, key: &str) -> Result<(), String> {
        if self.memory().contains_key(key) && !self.backing.keyring_missing() {
            return Err("The keyring didn't take the credential".into());
        }
        Ok(())
    }

    /// Let this run sign in with a secret the config file in `dir` still has,
    /// unless there's one stored. The next `move_in` doesn't count it as
    /// stored.
    pub(crate) fn use_from_file(&self, dir: &Path, key: &str, secret: &str) {
        let from_file = FromFile {
            secret: secret.into(),
            still_in: Some(dir.to_path_buf()),
        };
        self.file_copies().insert(key.into(), from_file);
    }

    /// The config file has no clear text any more. What only this process
    /// has of it stays.
    pub(crate) fn none_in_file(&self) {
        self.file_copies().retain(|_, copy| copy.still_in.is_none());
    }
}

/// What `move_in` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MovedIn {
    Stored,
    HadNewer,
}

impl<B: Backing> SecretStore for Stored<B> {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        if self.in_doubt().contains(key) {
            return Ok(None);
        }
        if let Some(secret) = self.newer_than_keyring(key)? {
            return Ok(Some(secret));
        }
        let stored = self.backing.keyring_get(key);
        let Some(copy) = self.file_copies().get(key).cloned() else {
            return stored;
        };
        match &stored {
            Ok(None) => {}
            Err(_) if self.backing.keyring_missing() => {}
            _ => return stored,
        }
        let still_there = |dir: &PathBuf| clear_text::still_has(dir, key, &copy.secret);
        if copy.still_in.as_ref().is_none_or(still_there) {
            return Ok(Some(copy.secret));
        }
        // Another process moved it, perhaps since the look above.
        self.backing.keyring_get(key)
    }

    /// Always succeeds: the keyring, else the vault if it's open, else
    /// memory.
    fn set(&self, key: &str, secret: &str) -> Result<(), String> {
        self.file_copies().remove(key);
        self.in_doubt().remove(key);
        match self.backing.keyring_set(key, secret) {
            Ok(()) => {
                self.memory().remove(key);
                if let Err(e) = self.backing.vault_delete(key) {
                    log::warn!("Couldn't delete the vault's older copy of {key}: {e}");
                }
            }
            Err(keyring) => match self.backing.vault_set(key, secret) {
                Ok(()) => {
                    self.memory().remove(key);
                }
                Err(vault) => {
                    log::warn!(
                        "Keyring unavailable ({keyring}), and {vault}; the credential for \
                         {key} is kept in memory only, and will be asked for again after \
                         a restart"
                    );
                    self.memory().insert(key.into(), secret.into());
                }
            },
        }
        Ok(())
    }

    fn discard(&self, key: &str) -> Result<(), String> {
        self.memory().remove(key);
        self.file_copies().remove(key);
        self.in_doubt().remove(key);
        let failed: Vec<String> = [
            self.backing.keyring_delete(key),
            self.backing.vault_delete(key).map_err(|e| e.to_string()),
        ]
        .into_iter()
        .filter_map(Result::err)
        .collect();
        match failed.is_empty() {
            true => Ok(()),
            false => Err(failed.join("; ")),
        }
    }

    fn account_exists(&self, key: &str) -> bool {
        self.backing.account_exists(key)
    }

    fn lock_dir(&self) -> Option<PathBuf> {
        self.backing.lock_dir()
    }

    fn held(&self, key: &str) -> Held {
        Held {
            memory: self.memory().get(key).cloned(),
            from_file: self.file_copies().get(key).cloned(),
            in_doubt: self.in_doubt().contains(key),
            vault: self.backing.vault_get(key).ok(),
            keyring: self.backing.keyring_get(key).ok(),
        }
    }

    fn put_back(&self, key: &str, stored: &str, held: Held) -> Result<(), String> {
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
        match held.memory {
            Some(before) => self.memory().insert(key.into(), before),
            None => self.memory().remove(key),
        };
        match held.from_file {
            Some(before) => self.file_copies().insert(key.into(), before),
            None => self.file_copies().remove(key),
        };
        if held.in_doubt {
            self.in_doubt().insert(key.into());
        }
        keyring.and(vault.map_err(|e| e.to_string()))
    }
}

#[cfg(test)]
#[path = "secrets_tests.rs"]
pub(crate) mod tests;
