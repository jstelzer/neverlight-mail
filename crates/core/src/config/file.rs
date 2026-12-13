//! The config file (`~/.config/neverlight-mail/config.json`): what is stored
//! per account, how credentials are stored, and loading, saving and removing
//! accounts.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::account::AccountId;
use crate::engine::account_identity::ServerIdentity;
use crate::engine::secrets::{APP_PASSWORDS, REFRESH_TOKENS, SecretStore};

/// Capabilities discovered during account setup.
/// Stored alongside the account so we don't need to re-probe on every launch.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AccountCapabilities {
    /// Cached JMAP session resource URL (from `.well-known/jmap` discovery).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jmap_session_url: Option<String>,
    /// Whether the server advertises JMAP push (EventSource).
    #[serde(default)]
    pub supports_push: bool,
    /// Whether the server advertises JMAP EmailSubmission.
    #[serde(default)]
    pub supports_submission: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileAccountConfig {
    pub id: AccountId,
    pub label: String,
    /// JMAP session URL (e.g. "https://api.fastmail.com/jmap/session").
    pub jmap_url: String,
    pub username: String,
    /// How auth credentials are stored.
    /// Uses `auth` for new OAuth-aware format, falls back to `auth_token` for legacy.
    #[serde(alias = "auth_token")]
    pub auth: AuthBackend,
    #[serde(default)]
    pub email_addresses: Vec<String>,
    #[serde(default)]
    pub capabilities: AccountCapabilities,
    /// Whether to sync older mail in the background. Off unless set.
    #[serde(default, skip_serializing_if = "HistorySync::is_off")]
    pub history_sync: HistorySync,
    /// Who the server says this account is, once known (setup or a connect).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_identity: Option<ServerIdentity>,
}

/// Background history sync for an account (`backfill`). Without it, older
/// mail loads only as a list is paged.
///
/// On disk: `"history_sync": {"mode": "on", "max_per_mailbox": 5000}`, or
/// absent for `Off`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum HistorySync {
    #[default]
    Off,
    On {
        /// Stop once the cache holds this many emails of a mailbox.
        /// `None` syncs every mailbox to its oldest email.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_per_mailbox: Option<u32>,
    },
}

impl HistorySync {
    pub fn is_off(&self) -> bool {
        *self == HistorySync::Off
    }
}

/// On-disk auth credential storage. Backward-compatible: existing configs with
/// `"backend": "keyring"` or `"backend": "plaintext"` deserialize unchanged.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "backend")]
pub enum AuthBackend {
    /// App password stored in OS keyring.
    #[serde(rename = "keyring")]
    Keyring,
    /// An app password in clear text, from older versions. Only ever read:
    /// the first read moves it to the keyring (or memory) and rewrites the
    /// account as `keyring` (`secrets`). Nothing writes it.
    #[serde(rename = "plaintext")]
    Plaintext { value: String },
    /// OAuth 2.0 credentials. Refresh token in keyring, client_id in config.
    #[serde(rename = "oauth")]
    OAuth {
        issuer: String,
        client_id: String,
        resource: String,
        token_endpoint: String,
        /// What the sign-in was granted (#176), asked for again on every
        /// renewal so a refresh can't narrow it. `None`: signed in before
        /// it was kept, so its renewals ask for mail only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scope: Option<String>,
        /// A refresh token in clear text, from older versions. Only ever
        /// read, then moved out (`secrets`). Nothing writes it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        refresh_token_plaintext: Option<String>,
    },
}

impl AuthBackend {
    /// Whether this carries a secret in clear text (only ever read from an
    /// older version's file).
    pub(crate) fn has_clear_text(&self) -> bool {
        matches!(
            self,
            Self::Plaintext { .. }
                | Self::OAuth {
                    refresh_token_plaintext: Some(_),
                    ..
                }
        )
    }
}

/// Legacy alias for backward compatibility in setup.rs and other call sites.
pub(crate) type PasswordBackend = AuthBackend;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MultiAccountFileConfig {
    pub accounts: Vec<FileAccountConfig>,
}

impl MultiAccountFileConfig {
    pub fn load() -> Result<Option<Self>, String> {
        let path = config_path();
        if !path.exists() {
            return Ok(None);
        }
        let data = fs::read_to_string(&path).map_err(|e| format!("read config: {e}"))?;

        if let Ok(multi) = serde_json::from_str::<MultiAccountFileConfig>(&data) {
            return Ok(Some(multi));
        }

        Err("Failed to parse config file".into())
    }

    /// Write the file, unless an account still carries a secret in clear
    /// text: a credential never reaches the disk unencrypted (`secrets`).
    /// Reading moves old clear-text secrets out first, so this only stops a
    /// bug.
    pub fn save(&self) -> Result<(), String> {
        self.check_no_clear_text()?;
        let path = config_path();
        let data =
            serde_json::to_string_pretty(self).map_err(|e| format!("serialize config: {e}"))?;
        atomic_write(&path, data.as_bytes())
    }

    /// `Err` naming the first account that holds a credential in clear text.
    pub(crate) fn check_no_clear_text(&self) -> Result<(), String> {
        match self.accounts.iter().find(|a| a.auth.has_clear_text()) {
            Some(account) => Err(format!(
                "refusing to write the config file: account {} holds a credential in clear text",
                account.id
            )),
            None => Ok(()),
        }
    }

    /// Take an account out of the list. `None` if no account has that ID.
    pub fn remove(&mut self, account_id: &str) -> Option<FileAccountConfig> {
        let pos = self.accounts.iter().position(|a| a.id == account_id)?;
        Some(self.accounts.remove(pos))
    }
}

/// Remove an account from the config file and delete its stored credential
/// (app password or OAuth refresh token). The cache is separate: callers
/// clear it with `CacheHandle::remove_account`. A credential that can't be
/// deleted is logged, not an error: the account is already gone.
pub fn remove_account(account_id: &str) -> Result<FileAccountConfig, String> {
    let mut multi = MultiAccountFileConfig::load()?.ok_or("No config file")?;
    let removed = multi
        .remove(account_id)
        .ok_or_else(|| format!("Account '{account_id}' not found"))?;
    multi.save()?;
    let forgotten = match &removed.auth {
        AuthBackend::Keyring | AuthBackend::Plaintext { .. } => APP_PASSWORDS.discard(
            &crate::engine::keyring::password_key(&removed.username, &removed.jmap_url),
        ),
        AuthBackend::OAuth { .. } => REFRESH_TOKENS.discard(&removed.id),
    };
    if let Err(e) = forgotten {
        log::warn!("Removed account {account_id}; its credential stays: {e}");
    }
    Ok(removed)
}

pub(crate) fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("neverlight-mail")
}

fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

/// Write data to a temp file then atomically rename into place.
/// Prevents truncation/corruption on crash or concurrent access.
///
/// Durable too: the temp file is flushed before the rename, and on Unix the
/// directory after it, so a power loss can't bring the old file back. For
/// the vault that matters: the old file's refresh token is one the server
/// already replaced, and presenting it may get the sign-in revoked.
///
/// The config directory holds credentials (an older version's clear-text
/// copy, the vault), so on Unix the file is the owner's alone (0600)
/// and so is its directory (0700), whatever the umask. The temp file is
/// created fresh with that mode, so the rename also tightens a file an older
/// version left readable.
pub(crate) fn atomic_write(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        private_dir(parent).map_err(|e| format!("create config dir: {e}"))?;
    }
    let tmp = path.with_extension("tmp");
    write_private(&tmp, data).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("write temp file: {e}")
    })?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("rename config: {e}")
    })?;
    // The rename is done; a failed flush only leaves it less certain to
    // survive a power loss, so it's reported, not an error.
    #[cfg(unix)]
    if let Some(parent) = path.parent()
        && let Err(e) = fs::File::open(parent).and_then(|dir| dir.sync_all())
    {
        log::warn!("Couldn't flush {} to disk: {e}", parent.display());
    }
    Ok(())
}

/// Open (or make) an owner-only lock file, its directory made as the
/// config directory is. Lock it with `File::try_lock`; the OS releases it
/// when the file is dropped or the process ends, however it ends.
pub(crate) fn open_lock_file(path: &Path) -> io::Result<fs::File> {
    if let Some(parent) = path.parent() {
        private_dir(parent)?;
    }
    let mut options = fs::OpenOptions::new();
    options.create(true).truncate(false).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

/// Create `dir` (and missing parents) owner-only, and make an existing `dir`
/// owner-only.
fn private_dir(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        builder.mode(0o700).create(dir)?;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
    }
    #[cfg(not(unix))]
    builder.create(dir)
}

/// Write `data` to a new owner-only file at `path`, replacing a leftover one
/// (whose mode would otherwise carry over), and flush it to disk.
fn write_private(path: &Path, data: &[u8]) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(data)?;
    file.sync_all()
}

#[cfg(test)]
#[path = "file_tests.rs"]
mod tests;
