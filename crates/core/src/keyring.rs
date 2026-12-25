//! The OS keyring (macOS Keychain, Secret Service, Windows Credential
//! Manager), one entry per secret. What to do when it fails is `secrets.rs`'s
//! business: never a file in clear text.

use crate::engine::config::current_home;

/// The service this app's entries are under: each `Home` has its own.
fn service() -> &'static str {
    current_home().name()
}

/// The entry for an account's app password or API token.
pub(crate) fn password_key(username: &str, server: &str) -> String {
    format!("{username}@{server}")
}

/// The entry for an OAuth account's refresh token.
pub(crate) fn refresh_key(account_id: &str) -> String {
    format!("oauth-refresh:{account_id}")
}

/// Whether the keyring can be read: a lookup of an entry nobody makes
/// answers "none" if it can, an error if it can't (no Secret Service).
pub(crate) fn works() -> bool {
    find("keyring-check").is_ok()
}

/// Whether this host has no keyring at all: Linux with no Secret Service.
/// A locked one isn't missing (it still answers a lookup), and macOS and
/// Windows always have one, so an error there passes.
pub(crate) fn missing() -> bool {
    cfg!(target_os = "linux")
        && matches!(
            keyring::Entry::new(service(), "keyring-check").and_then(|e| e.get_password()),
            Err(keyring::Error::PlatformFailure(_))
        )
}

fn entry(service: &str, key: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(service, key).map_err(|e| {
        log::error!("keyring Entry::new failed for key={key:?}: {e}");
        format!("keyring error: {e}")
    })
}

/// The secret, or `None` if the keyring has none. `Err` only if the keyring
/// can't be read.
pub(crate) fn find(key: &str) -> Result<Option<String>, String> {
    find_in(service(), key)
}

/// `find`, under a service that may be another app's (`config::adopt`).
pub(crate) fn find_in(service: &str, key: &str) -> Result<Option<String>, String> {
    log::debug!("keyring GET: service={service:?} key={key:?}");
    match entry(service, key)?.get_password() {
        Ok(secret) => Ok(Some(secret)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => {
            log::warn!("keyring get failed for key={key:?}: {e}");
            Err(format!("keyring get: {e}"))
        }
    }
}

pub(crate) fn set(key: &str, secret: &str) -> Result<(), String> {
    let service = service();
    log::debug!("keyring SET: service={service:?} key={key:?}");
    entry(service, key)?.set_password(secret).map_err(|e| {
        log::error!("keyring set failed for key={key:?}: {e}");
        format!("keyring set: {e}")
    })
}

/// Delete the entry; one that isn't there is already deleted.
pub(crate) fn delete(key: &str) -> Result<(), String> {
    delete_in(service(), key)
}

/// `delete`, under a service that may be another app's (`config::adopt`).
pub(crate) fn delete_in(service: &str, key: &str) -> Result<(), String> {
    log::debug!("keyring DELETE: service={service:?} key={key:?}");
    match entry(service, key)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => {
            log::warn!("keyring delete failed for key={key:?}: {e}");
            Err(format!("keyring delete: {e}"))
        }
    }
}
