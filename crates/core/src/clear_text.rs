//! Moving the clear-text credentials older versions left in the config
//! file (the `plaintext` backend, `refresh_token_plaintext`) to where
//! `secrets` keeps them, and out of the file.
//!
//! All of them at once: the file is never written while it holds one
//! (`check_no_clear_text`), so clearing them one by one, or changing
//! anything else first, is refused. Runs before accounts are resolved, so
//! what a run couldn't finish the next one does.

use std::path::Path;

use crate::engine::config::{AuthBackend, FileAccountConfig, MultiAccountFileConfig, config_dir};
use crate::engine::keyring::password_key;
use crate::engine::secrets::{
    APP_PASSWORDS, Backing, Held, MovedIn, REFRESH_TOKENS, SecretStore, Stored,
};

/// A credential in clear text, as an account's entry has it.
#[derive(Clone, PartialEq, Eq)]
enum ClearText {
    AppPassword { key: String, secret: String },
    RefreshToken { account_id: String, secret: String },
}

impl ClearText {
    fn of(account: &FileAccountConfig) -> Option<Self> {
        match &account.auth {
            AuthBackend::Plaintext { value } => Some(Self::AppPassword {
                key: password_key(&account.username, &account.jmap_url),
                secret: value.clone(),
            }),
            AuthBackend::OAuth {
                refresh_token_plaintext: Some(token),
                ..
            } => Some(Self::RefreshToken {
                account_id: account.id.clone(),
                secret: token.clone(),
            }),
            AuthBackend::OAuth { .. } | AuthBackend::Keyring => None,
        }
    }

    /// Where it's stored, by its store's key.
    fn key(&self) -> &str {
        match self {
            Self::AppPassword { key, .. } => key,
            Self::RefreshToken { account_id, .. } => account_id,
        }
    }

    fn secret(&self) -> &str {
        match self {
            Self::AppPassword { secret, .. } | Self::RefreshToken { secret, .. } => secret,
        }
    }

    /// Its store and key: two accounts can share a password's.
    fn place(&self) -> (u8, &str) {
        match self {
            Self::AppPassword { key, .. } => (0, key),
            Self::RefreshToken { account_id, .. } => (1, account_id),
        }
    }

    fn clear(auth: &mut AuthBackend) {
        match auth {
            AuthBackend::Plaintext { .. } => *auth = AuthBackend::Keyring,
            AuthBackend::OAuth {
                refresh_token_plaintext,
                ..
            } => *refresh_token_plaintext = None,
            AuthBackend::Keyring => {}
        }
    }

    /// Whether `account` signs in with the stored secret this became.
    fn belongs_to(&self, account: &FileAccountConfig) -> bool {
        match (self, &account.auth) {
            (Self::RefreshToken { account_id, .. }, AuthBackend::OAuth { .. }) => {
                account.id == *account_id
            }
            (
                Self::AppPassword { key, .. },
                AuthBackend::Keyring | AuthBackend::Plaintext { .. },
            ) => password_key(&account.username, &account.jmap_url) == *key,
            _ => false,
        }
    }
}

/// Move every clear-text credential out of this app's config file.
pub(crate) fn move_out() -> Result<(), String> {
    move_out_of(&config_dir(), &APP_PASSWORDS, &REFRESH_TOKENS)
}

/// Whether the config file in `dir` still has `secret` for `key` in clear
/// text; not if it can't be read.
pub(crate) fn still_has(dir: &Path, key: &str, secret: &str) -> bool {
    let Ok(Some(config)) = MultiAccountFileConfig::load_in(dir) else {
        return false;
    };
    config
        .accounts
        .iter()
        .filter_map(ClearText::of)
        .any(|c| c.key() == key && c.secret() == secret)
}

/// How often to start over because the file changed meanwhile.
const TRIES: u32 = 3;

fn move_out_of(
    dir: &Path,
    passwords: &Stored<impl Backing>,
    refresh_tokens: &Stored<impl Backing>,
) -> Result<(), String> {
    let mut tries = 0;
    loop {
        tries += 1;
        match try_move_out(dir, passwords, refresh_tokens)? {
            Moved::Out => {
                passwords.none_in_file();
                refresh_tokens.none_in_file();
                return Ok(());
            }
            Moved::ChangedMeanwhile if tries < TRIES => {}
            Moved::ChangedMeanwhile => return Err("the config file keeps changing".into()),
        }
    }
}

enum Moved {
    Out,
    /// A credential in the file isn't the one read. Nothing was changed.
    ChangedMeanwhile,
}

fn try_move_out(
    dir: &Path,
    passwords: &Stored<impl Backing>,
    refresh_tokens: &Stored<impl Backing>,
) -> Result<Moved, String> {
    let config = MultiAccountFileConfig::load_in(dir)?.unwrap_or_default();
    let mut found: Vec<ClearText> = config.accounts.iter().filter_map(ClearText::of).collect();
    if found.is_empty() {
        return Ok(Moved::Out);
    }
    // Each key once, in one order: two processes doing this can't each wait
    // for the other.
    found.sort_by(|a, b| a.place().cmp(&b.place()));
    let mut to_store = found.clone();
    to_store.dedup_by(|a, b| a.place() == b.place());

    // Held until the file is written: a sign-in meanwhile waits, then
    // stores over what was moved.
    let mut held_still = Vec::new();
    let store = |credential: &ClearText| -> &dyn SecretStore {
        match credential {
            ClearText::AppPassword { .. } => passwords,
            ClearText::RefreshToken { .. } => refresh_tokens,
        }
    };
    for credential in &to_store {
        held_still.push(store(credential).lock(credential.key())?);
    }

    // Stored first, and outside the file's lock: a keyring may ask the user.
    let mut stored: Vec<(&ClearText, Held)> = Vec::new();
    let put_back = |stored: Vec<(&ClearText, Held)>| {
        for (credential, before) in stored {
            let undone = store(credential).put_back(credential.key(), credential.secret(), before);
            if let Err(e) = undone {
                log::warn!("Couldn't undo moving a credential: {e}");
            }
        }
    };
    // They're still in the file, so not kept anywhere a later try would take
    // for newer; this run can still sign in.
    let leave_in_file = |stored: Vec<(&ClearText, Held)>| {
        put_back(stored);
        for credential in &to_store {
            let (key, secret) = (credential.key(), credential.secret());
            match credential {
                ClearText::AppPassword { .. } => passwords.use_from_file(dir, key, secret),
                ClearText::RefreshToken { .. } => refresh_tokens.use_from_file(dir, key, secret),
            }
        }
    };
    for credential in &to_store {
        let (key, secret) = (credential.key(), credential.secret());
        let before = store(credential).held(key);
        let moved = match credential {
            ClearText::AppPassword { .. } => passwords.move_in(key, secret),
            ClearText::RefreshToken { .. } => refresh_tokens.move_in(key, secret),
        };
        match moved {
            Ok(MovedIn::Stored) => stored.push((credential, before)),
            Ok(MovedIn::HadNewer) => {}
            Err(e) => {
                stored.push((credential, before));
                leave_in_file(stored);
                return Err(e);
            }
        }
    }

    let written = MultiAccountFileConfig::update_in(dir, |config| {
        let mut still = config.accounts.iter().filter_map(ClearText::of);
        if !still.all(|c| found.contains(&c)) {
            return Ok(None);
        }
        for account in &mut config.accounts {
            ClearText::clear(&mut account.auth);
        }
        Ok(Some(config.accounts.clone()))
    });
    match written {
        Ok(Some(accounts)) => {
            // An account removed meanwhile takes its credential with it.
            stored.retain(|(c, _)| !accounts.iter().any(|a| c.belongs_to(a)));
            put_back(stored);
            Ok(Moved::Out)
        }
        Ok(None) => {
            put_back(stored);
            Ok(Moved::ChangedMeanwhile)
        }
        Err(e) => {
            leave_in_file(stored);
            Err(e)
        }
    }
}

#[cfg(test)]
#[path = "clear_text_tests.rs"]
mod tests;
