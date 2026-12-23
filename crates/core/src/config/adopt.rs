//! The TUI's accounts, copied once from the config it used to share with
//! the desktop app (#377). They keep their IDs, so the TUI's cache, drafts
//! and outbox stay theirs. App passwords are copied too. A refresh token is
//! never in two apps' hands: a server may replace it at each use and take
//! the old one for stolen, and end the sign-in. So it moves if no desktop
//! app uses these files, and otherwise stays the desktop's: the TUI's
//! account is signed out, and asks for a sign-in of its own.

use std::path::{Path, PathBuf};

use super::file::{
    AuthBackend, CONFIG_FILE, FileAccountConfig, MultiAccountFileConfig, config_dir,
};
use super::home::{Home, TUI_CHOICES, databases_dir};
use crate::engine::keyring::{self, password_key, refresh_key};
use crate::engine::secrets::{APP_PASSWORDS, REFRESH_TOKENS, SecretStore};

/// What `adopt_desktop_accounts` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adopted {
    /// The TUI has a config of its own: nothing to do.
    Already,
    /// A new TUI, or no accounts to copy: it starts with none.
    Nothing,
    /// This many accounts are the TUI's own now.
    Accounts(usize),
}

/// The first time the TUI runs with a config of its own: copy the accounts
/// it used to share. After `use_tui_home`, and with the vault open if there
/// is one, so what's stored lasts. The config is written last, so a run
/// that's cut short starts over.
pub fn adopt_desktop_accounts() -> Result<Adopted, String> {
    let places = Places {
        shared: Home::Desktop.config_dir(),
        own: config_dir(),
        databases: databases_dir(),
    };
    let credentials = Credentials {
        shared_passwords: &Shared(|key| key.to_string()),
        shared_tokens: &Shared(refresh_key),
        passwords: &*APP_PASSWORDS,
        tokens: &*REFRESH_TOKENS,
    };
    adopt(&places, &credentials)
}

struct Places {
    /// The desktop app's config directory, once the TUI's too.
    shared: PathBuf,
    /// The TUI's.
    own: PathBuf,
    databases: PathBuf,
}

struct Credentials<'a> {
    shared_passwords: &'a dyn SecretStore,
    shared_tokens: &'a dyn SecretStore,
    passwords: &'a dyn SecretStore,
    tokens: &'a dyn SecretStore,
}

/// The desktop's keyring entries, `.0` naming the one for a key.
struct Shared(fn(&str) -> String);

impl SecretStore for Shared {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        keyring::find_in(Home::Desktop.name(), &(self.0)(key))
    }
    fn set(&self, _key: &str, _secret: &str) -> Result<(), String> {
        Err("the desktop app's credentials aren't the TUI's to write".into())
    }
    fn discard(&self, key: &str) -> Result<(), String> {
        keyring::delete_in(Home::Desktop.name(), &(self.0)(key))
    }
}

/// Who else uses the shared directory.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SharedWith {
    /// A desktop app has run on this machine.
    Desktop,
    /// None has (a headless host): everything there is the TUI's.
    Nobody,
}

impl Places {
    fn has_database(&self, app: &str) -> bool {
        ["cache", "drafts"]
            .iter()
            .any(|kind| self.databases.join(format!("{kind}-{app}.db")).exists())
    }

    fn shared_with(&self) -> SharedWith {
        // COSMIC's databases, and the Mac app's.
        match self.has_database("cosmic") || self.has_database("neverlight-mail") {
            true => SharedWith::Desktop,
            false => SharedWith::Nobody,
        }
    }

    fn tui_was_used(&self) -> bool {
        self.has_database("tui")
            || self.own.join("vault.key").exists()
            || TUI_CHOICES.iter().any(|f| self.shared.join(f).exists())
    }
}

fn adopt(places: &Places, credentials: &Credentials) -> Result<Adopted, String> {
    if places.own.join(CONFIG_FILE).exists() {
        return Ok(Adopted::Already);
    }
    let shared_with = places.shared_with();
    let mut config = match shared_with == SharedWith::Nobody || places.tui_was_used() {
        true => MultiAccountFileConfig::read(&places.shared.join(CONFIG_FILE))?.unwrap_or_default(),
        // A new TUI next to a desktop app: its accounts are the desktop's.
        false => MultiAccountFileConfig::default(),
    };
    for account in &mut config.accounts {
        take_credential(account, credentials, shared_with);
    }
    config.create_in(&places.own)?;
    if shared_with == SharedWith::Nobody {
        clear_old_secrets(&places.shared);
    }
    Ok(match config.accounts.len() {
        0 => Adopted::Nothing,
        n => Adopted::Accounts(n),
    })
}

/// Bring `account`'s credential along, and take any clear-text one an old
/// version left out of the entry. One that can't be brought is asked for.
fn take_credential(
    account: &mut FileAccountConfig,
    credentials: &Credentials,
    shared_with: SharedWith,
) {
    let taken = match &mut account.auth {
        AuthBackend::Keyring | AuthBackend::Plaintext { .. } => {
            let key = password_key(&account.username, &account.jmap_url);
            let clear = match std::mem::replace(&mut account.auth, AuthBackend::Keyring) {
                AuthBackend::Plaintext { value } => Some(value),
                _ => None,
            };
            copy(
                &key,
                clear,
                credentials.shared_passwords,
                credentials.passwords,
            )
        }
        AuthBackend::OAuth {
            refresh_token_plaintext,
            ..
        } => {
            let clear = refresh_token_plaintext.take();
            match shared_with {
                SharedWith::Desktop => Ok(()),
                SharedWith::Nobody => {
                    let (from, to) = (credentials.shared_tokens, credentials.tokens);
                    copy(&account.id, clear, from, to).and_then(|()| from.discard(&account.id))
                }
            }
        }
    };
    if let Err(e) = taken {
        log::warn!(
            "Account {}: its credential didn't come along: {e}",
            account.id
        );
    }
}

/// Copy the secret under `key`, unless `to` has one: that's newer (the
/// vault's, or an earlier run's that was cut short).
fn copy(
    key: &str,
    clear: Option<String>,
    from: &dyn SecretStore,
    to: &dyn SecretStore,
) -> Result<(), String> {
    if to.get(key).is_ok_and(|secret| secret.is_some()) {
        return Ok(());
    }
    let secret = match from.get(key) {
        Ok(Some(secret)) => secret,
        // As the desktop's own first read does (`secrets`).
        other => match clear {
            Some(secret) => secret,
            None => return other.map(|_| ()),
        },
    };
    to.set(key, &secret)
}

/// Nobody reads the shared config again, so nothing else would move an old
/// version's clear-text secrets out of it.
fn clear_old_secrets(shared: &Path) {
    if !shared.join(CONFIG_FILE).exists() {
        return;
    }
    let cleared = MultiAccountFileConfig::update_in(shared, |config| {
        for account in &mut config.accounts {
            match &mut account.auth {
                auth @ AuthBackend::Plaintext { .. } => *auth = AuthBackend::Keyring,
                AuthBackend::OAuth {
                    refresh_token_plaintext,
                    ..
                } => *refresh_token_plaintext = None,
                AuthBackend::Keyring => {}
            }
        }
        Ok(())
    });
    if let Err(e) = cleared {
        log::warn!("Couldn't clear the old config's credentials: {e}");
    }
}

#[cfg(test)]
#[path = "adopt_tests.rs"]
mod tests;
