//! Credentials on a host with no keyring (#151): a file encrypted under a
//! passphrase, never clear text. Only a frontend that asks for the
//! passphrase opens it (the TUI, at start); for the others it stays shut,
//! and `secrets` keeps what the keyring won't take in memory, as before.
//!
//! Two files in the config directory, both owner-only:
//! - `vault.key`: an age key (`age::pq`), encrypted under the passphrase
//!   (scrypt);
//! - `vault.age`: the secrets, a JSON map by keyring entry name, encrypted
//!   to that key.
//!
//! So the passphrase is needed once, to open the vault, and the slow
//! scrypt runs only then. A write (a refresh token renewed) re-encrypts
//! the map to the key, which takes no passphrase and no time. The key is in
//! clear only in this process's memory, and a secret only while it's used;
//! the temporary file a write renames into place is already encrypted.
//!
//! One process owns the vault while it runs: opening it takes an exclusive
//! lock (`vault.lock`) that is held until the process exits, and a second
//! process is refused (`InUse`). Two processes with one refresh token would
//! race its rotation (both present it, and the second is superseded, which
//! a server may answer by revoking the sign-in); a second host or instance
//! gets a grant of its own instead (#151).

use std::collections::HashMap;
use std::io::{Read, Write};
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use age::secrecy::{ExposeSecret, SecretString};

use crate::engine::config::{atomic_write, config_dir, open_lock_file};

/// The vault in the config directory.
pub(crate) static VAULT: LazyLock<Vault> = LazyLock::new(|| Vault::at(config_dir()));

/// Why the vault didn't open or take a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultError {
    /// The passphrase doesn't open it.
    WrongPassphrase,
    /// A new vault's passphrase is shorter than `MIN_PASSPHRASE`.
    TooShort,
    /// Not opened this run: the secret goes elsewhere.
    Shut,
    /// Another process has it open.
    InUse,
    /// There's already a vault (create).
    Exists,
    /// There's no vault (open).
    Missing,
    /// A file couldn't be read, written or decrypted.
    Failed(String),
}

impl std::fmt::Display for VaultError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WrongPassphrase => f.write_str("That passphrase doesn't open the vault"),
            Self::TooShort => write!(
                f,
                "The passphrase needs at least {MIN_PASSPHRASE} characters (a few words is \
                 easiest)"
            ),
            Self::Shut => f.write_str("The vault isn't open"),
            Self::InUse => f.write_str(
                "Another process has the vault open (one at a time: they would share its \
                 sign-ins' refresh tokens)",
            ),
            Self::Exists => f.write_str("There's already a vault"),
            Self::Missing => f.write_str("There's no vault"),
            Self::Failed(e) => write!(f, "Vault: {e}"),
        }
    }
}

impl std::error::Error for VaultError {}

/// The shortest passphrase a new vault takes. Length, not character classes
/// (NIST SP 800-63B): someone who takes the files can try passphrases
/// offline, slowed only by scrypt. Opening an existing vault takes any.
pub const MIN_PASSPHRASE: usize = 12;

/// Whether `passphrase` will do for a new vault.
pub fn check_passphrase(passphrase: &str) -> Result<(), VaultError> {
    match passphrase.chars().count() >= MIN_PASSPHRASE {
        true => Ok(()),
        false => Err(VaultError::TooShort),
    }
}

pub(crate) struct Vault {
    dir: PathBuf,
    /// Once opened: its key, and the lock this process holds until exit.
    open: Mutex<Option<Open>>,
}

struct Open {
    key: age::pq::Identity,
    _lock: std::fs::File,
}

type Secrets = HashMap<String, String>;

impl Vault {
    pub(crate) fn at(dir: PathBuf) -> Self {
        Self {
            dir,
            open: Mutex::default(),
        }
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    /// Move the files to `to`'s directory, which exists, unless there's a
    /// vault there. `InUse` if a process has this one open: it would go on
    /// renewing sign-ins it no longer owns. The key goes last: until it has,
    /// this is still the vault, and moving it again finishes the job.
    pub(crate) fn move_to(&self, to: &Self) -> Result<(), VaultError> {
        if !self.exists() || to.exists() {
            return Ok(());
        }
        let _lock = self.claim()?;
        for (from, to) in [
            (self.secrets_path(), to.secrets_path()),
            (self.key_path(), to.key_path()),
        ] {
            match std::fs::rename(&from, &to) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(VaultError::Failed(format!("move {}: {e}", from.display())));
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn key_path(&self) -> PathBuf {
        self.dir.join("vault.key")
    }

    fn secrets_path(&self) -> PathBuf {
        self.dir.join("vault.age")
    }

    fn state(&self) -> MutexGuard<'_, Option<Open>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether this host has a vault (open or not).
    pub(crate) fn exists(&self) -> bool {
        self.key_path().exists()
    }

    /// This process's claim on the vault, kept while it runs; `InUse` if
    /// another process has it. Released when the file is dropped (or the
    /// process exits, however it ends).
    fn claim(&self) -> Result<std::fs::File, VaultError> {
        let fail = |e: std::io::Error| VaultError::Failed(format!("lock the vault: {e}"));
        let file = open_lock_file(&self.dir.join("vault.lock")).map_err(fail)?;
        match file.try_lock() {
            Ok(()) => Ok(file),
            Err(std::fs::TryLockError::WouldBlock) => Err(VaultError::InUse),
            Err(std::fs::TryLockError::Error(e)) => Err(fail(e)),
        }
    }

    /// Make a new, empty vault under `passphrase`, and open it.
    pub(crate) fn create(&self, passphrase: SecretString) -> Result<(), VaultError> {
        check_passphrase(passphrase.expose_secret())?;
        if self.exists() {
            return Err(VaultError::Exists);
        }
        let lock = self.claim()?;
        // Another process may have made one meanwhile.
        if self.exists() {
            return Err(VaultError::Exists);
        }
        let key = age::pq::Identity::generate();
        let sealed = seal(
            key.to_string().expose_secret().as_bytes(),
            age::Encryptor::with_user_passphrase(passphrase),
        )?;
        // The secrets first: a key without them is a vault that won't open.
        self.write(&key, &Secrets::new())?;
        atomic_write(&self.key_path(), &sealed).map_err(VaultError::Failed)?;
        *self.state() = Some(Open { key, _lock: lock });
        Ok(())
    }

    /// Open the vault with `passphrase`. scrypt makes this slow on purpose
    /// (about a second). A wrong passphrase writes nothing.
    pub(crate) fn open(&self, passphrase: SecretString) -> Result<(), VaultError> {
        if !self.exists() {
            return Err(VaultError::Missing);
        }
        // Before the passphrase is tried: another owner is the answer.
        let lock = self.claim()?;
        let sealed_key = match std::fs::read(self.key_path()) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(VaultError::Missing),
            Err(e) => return Err(VaultError::Failed(format!("read the vault key: {e}"))),
        };
        let identity = age::scrypt::Identity::new(passphrase);
        let key_text = unseal(&sealed_key, &identity).map_err(|e| match e {
            Unsealed::NotForThisKey => VaultError::WrongPassphrase,
            Unsealed::Failed(e) => VaultError::Failed(e),
        })?;
        let key_text = String::from_utf8(key_text)
            .map_err(|_| VaultError::Failed("the vault key isn't text".into()))?;
        let key: age::pq::Identity = key_text
            .trim()
            .parse()
            .map_err(|e| VaultError::Failed(format!("the vault key: {e}")))?;
        // Check the secrets open with it now, not at the first sign-in.
        self.read(&key)?;
        *self.state() = Some(Open { key, _lock: lock });
        Ok(())
    }

    pub(crate) fn get(&self, name: &str) -> Result<Option<String>, VaultError> {
        let state = self.state();
        let open = state.as_ref().ok_or(VaultError::Shut)?;
        Ok(self.read(&open.key)?.remove(name))
    }

    pub(crate) fn set(&self, name: &str, secret: &str) -> Result<(), VaultError> {
        self.change(|secrets| secrets.insert(name.into(), secret.into()).as_deref() != Some(secret))
    }

    /// Delete `name`; one that isn't there, or a shut vault, is no error:
    /// nothing is left in it either way that this run can reach.
    pub(crate) fn delete(&self, name: &str) -> Result<(), VaultError> {
        match self.change(|secrets| secrets.remove(name).is_some()) {
            Err(VaultError::Shut) => Ok(()),
            other => other,
        }
    }

    /// Read the vault, apply `change`, and write it if that changed
    /// anything. The write replaces the file
    /// whole (a new file renamed over it), so a crash leaves the old
    /// secrets or the new ones, never a mix.
    fn change(&self, change: impl FnOnce(&mut Secrets) -> bool) -> Result<(), VaultError> {
        let state = self.state();
        let open = state.as_ref().ok_or(VaultError::Shut)?;
        let mut secrets = self.read(&open.key)?;
        match change(&mut secrets) {
            true => self.write(&open.key, &secrets),
            false => Ok(()),
        }
    }

    /// The secrets as the file has them; none if there's no file yet.
    fn read(&self, key: &age::pq::Identity) -> Result<Secrets, VaultError> {
        let sealed = match std::fs::read(self.secrets_path()) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Secrets::new()),
            Err(e) => return Err(VaultError::Failed(format!("read the vault: {e}"))),
        };
        let json = unseal(&sealed, key).map_err(|e| match e {
            Unsealed::NotForThisKey => VaultError::Failed("vault.age isn't this vault's".into()),
            Unsealed::Failed(e) => VaultError::Failed(e),
        })?;
        serde_json::from_slice(&json)
            .map_err(|e| VaultError::Failed(format!("the vault's contents: {e}")))
    }

    fn write(&self, key: &age::pq::Identity, secrets: &Secrets) -> Result<(), VaultError> {
        let json = serde_json::to_vec(secrets)
            .map_err(|e| VaultError::Failed(format!("encode the vault: {e}")))?;
        let recipient = key.to_public();
        let encryptor =
            age::Encryptor::with_recipients(iter::once(&recipient as &dyn age::Recipient))
                .map_err(|e| VaultError::Failed(format!("encrypt the vault: {e}")))?;
        let sealed = seal(&json, encryptor)?;
        atomic_write(&self.secrets_path(), &sealed).map_err(VaultError::Failed)
    }
}

/// `plain`, encrypted by `encryptor` (binary age).
fn seal(plain: &[u8], encryptor: age::Encryptor) -> Result<Vec<u8>, VaultError> {
    let fail = |e: std::io::Error| VaultError::Failed(format!("encrypt: {e}"));
    let mut sealed = vec![];
    let mut writer = encryptor.wrap_output(&mut sealed).map_err(fail)?;
    writer.write_all(plain).map_err(fail)?;
    writer.finish().map_err(fail)?;
    Ok(sealed)
}

enum Unsealed {
    /// Not encrypted to this key (for a passphrase: the wrong one).
    NotForThisKey,
    Failed(String),
}

fn unseal(sealed: &[u8], identity: &dyn age::Identity) -> Result<Vec<u8>, Unsealed> {
    let decryptor =
        age::Decryptor::new(sealed).map_err(|e| Unsealed::Failed(format!("decrypt: {e}")))?;
    let mut reader = decryptor
        .decrypt(iter::once(identity))
        .map_err(|e| match e {
            age::DecryptError::DecryptionFailed | age::DecryptError::NoMatchingKeys => {
                Unsealed::NotForThisKey
            }
            e => Unsealed::Failed(format!("decrypt: {e}")),
        })?;
    let mut plain = vec![];
    reader
        .read_to_end(&mut plain)
        .map_err(|e| Unsealed::Failed(format!("decrypt: {e}")))?;
    Ok(plain)
}

#[cfg(test)]
#[path = "vault_tests.rs"]
mod tests;
