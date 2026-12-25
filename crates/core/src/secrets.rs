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
//! - `REFRESH_TOKENS`: OAuth refresh tokens, by account id, each with the
//!   grant it was issued to (`issued.rs`);
//! - `APP_PASSWORDS`: app passwords and API tokens, by `username@server`.
//!
//! Memory is read first, then the vault, then the keyring. That's only an
//! order to look in: another process may have the vault shut, so where a
//! secret is doesn't say which is newer (`stored.rs`). An open vault that
//! can't be read is an error, never a reason to use the keyring's.
//! Configs from older versions may hold a secret in clear text
//! (`refresh_token_plaintext`, the `plaintext` backend); `clear_text` moves
//! it here before accounts are resolved, and out of the file.

use std::collections::HashSet;
use std::fs::{File, TryLockError};
use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::engine::config::open_lock_file;
use crate::engine::keyring;
use crate::engine::vault::{VAULT, VaultError};

mod backings;
mod issued;
mod stored;

#[cfg(test)]
pub(crate) use backings::bare_grant_in;
pub(crate) use backings::{AppPasswords, RefreshTokens};
pub(crate) use issued::{BareGrant, Issued, IssuedTo, Kept};
use stored::{FromFile, Seen};
pub(crate) use stored::{MovedIn, Stored};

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

    /// A renewal replaced `current` with `new`: store it, unless `current`
    /// isn't what's stored any more, or another process may have stored a
    /// newer one. `false`: nothing was stored. Call it under `lock`.
    fn rotate(&self, key: &str, current: &str, new: &str) -> Result<bool, String> {
        if self.get(key)?.as_deref() != Some(current) {
            return Ok(false);
        }
        self.set(key, new)?;
        Ok(true)
    }

    /// As `rotate`, when `lock` can't be had: nothing stored is read or
    /// changed. `current` is never used again, and `new` is kept in memory
    /// for `finish_discard` to store. `false`: this store can't.
    fn keep_for_now(&self, _key: &str, _current: &str, _new: &str) -> bool {
        false
    }

    /// The server refused `refused` for good: don't use it again, wherever it's
    /// stored. Needs no `lock`, so it can't fail; `discard_refused` or
    /// `finish_discard` then deletes it.
    fn never_use(&self, _key: &str, _refused: &str) {}

    /// The server refused `refused` for good: discard it, but nothing another
    /// process may have stored since. Call it under `lock`.
    fn discard_refused(&self, key: &str, refused: &str) -> Result<(), String> {
        match self.get(key)?.as_deref() == Some(refused) {
            true => self.discard(key),
            false => Ok(()),
        }
    }

    /// Finish what `rotate` and `discard_refused` couldn't, if the store can be
    /// read now: store what only memory has, delete what's dead, and leave
    /// what another process stored. Takes `lock` itself, if there's any.
    fn finish_discard(&self, _key: &str) -> Result<(), String> {
        Ok(())
    }

    /// Which grant goes with a refresh token stored without its own.
    fn bare_grant(&self, _key: &str) -> Result<BareGrant, String> {
        Ok(BareGrant::AsAsked)
    }

    /// The secrets stored for `key` besides `secret`, still usable.
    fn others(&self, _key: &str, _secret: &str) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }

    /// Use `instead`, one of `others`, and not `secret` again in this run; it
    /// stays where it is.
    fn set_aside(&self, _key: &str, _secret: &str, _instead: &str) {}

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
    outdated: bool,
    in_doubt: bool,
    dead: Option<HashSet<String>>,
    seen: Option<Seen>,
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
    /// As `SecretStore::bare_grant`.
    fn bare_grant(&self, _key: &str) -> Result<BareGrant, String> {
        Ok(BareGrant::AsAsked)
    }
    /// Whether there's a vault this run hasn't opened: it may hold a newer
    /// secret than the keyring.
    fn vault_hidden(&self) -> bool {
        false
    }
    /// As `SecretStore::account_exists`.
    fn account_exists(&self, _key: &str) -> bool {
        true
    }
    /// As `SecretStore::lock_dir`.
    fn lock_dir(&self) -> Option<PathBuf> {
        None
    }
}

#[cfg(test)]
#[path = "secrets_tests.rs"]
pub(crate) mod tests;
