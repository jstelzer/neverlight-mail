//! Refreshing an OAuth account's access token, as
//! draft-ietf-mailmaint-oauth-public-08 §6.4 and §6.5 ask:
//!
//! - one refresh at a time per account, so two connects never present the
//!   same refresh token, one of them just superseded (which a server may
//!   take as theft and answer by revoking the whole sign-in);
//! - the refresh token read from where it's stored now, not from the copy
//!   loaded at startup, which a refresh since may have superseded;
//! - a new refresh token stored before the access token is used;
//! - a refresh token the server refused (`invalid_grant`, `invalid_client`)
//!   discarded, so the account asks for a new sign-in instead of trying it
//!   again.
//!
//! Tokens are kept in the OS keyring, else in memory, never in a file
//! (`Stored`); tests use their own store.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use neverlight_mail_oauth::OAuthError;

use crate::engine::config::{AuthBackend, MultiAccountFileConfig};
use crate::engine::error::ConnectError;
use crate::engine::keyring;
use crate::engine::session::OAUTH_SCOPE;

/// Where an account's refresh token lives.
pub(crate) trait RefreshTokenStore: Sync {
    /// The stored token; `None` if there is none (never signed in, or
    /// discarded). `Err` if the store can't be read.
    fn get(&self, account_id: &str) -> Result<Option<String>, String>;
    fn set(&self, account_id: &str, token: &str) -> Result<(), String>;
    fn discard(&self, account_id: &str) -> Result<(), String>;
}

/// What a refresh needs from the account's OAuth config.
pub(crate) struct Grant<'a> {
    pub(crate) account_id: &'a str,
    pub(crate) token_endpoint: &'a str,
    pub(crate) client_id: &'a str,
    pub(crate) resource: &'a str,
}

/// One lock per account, held for the whole read, refresh and store.
static IN_FLIGHT: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(Mutex::default);

fn account_lock(account_id: &str) -> Arc<tokio::sync::Mutex<()>> {
    IN_FLIGHT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(account_id.to_string())
        .or_default()
        .clone()
}

/// Refresh the account's access token and return it, once its new refresh
/// token, if any, is stored.
pub(crate) async fn refresh(
    grant: &Grant<'_>,
    store: &impl RefreshTokenStore,
) -> Result<String, ConnectError> {
    let lock = account_lock(grant.account_id);
    let _one_at_a_time = lock.lock().await;

    let current = store
        .get(grant.account_id)
        .map_err(ConnectError::TokenStore)?
        .ok_or(ConnectError::SignedOut)?;

    log::info!("Refreshing OAuth token for account {}", grant.account_id);
    let tokens = match neverlight_mail_oauth::refresh_access_token(
        grant.token_endpoint,
        grant.client_id,
        &current,
        OAUTH_SCOPE,
        grant.resource,
    )
    .await
    {
        Ok(tokens) => tokens,
        Err(e) => {
            if revoked(&e)
                && let Err(why) = store.discard(grant.account_id)
            {
                log::warn!("Couldn't discard the refused refresh token: {why}");
            }
            return Err(ConnectError::Refresh(e));
        }
    };

    if let Some(new) = tokens.refresh_token.as_deref()
        && new != current
    {
        store
            .set(grant.account_id, new)
            .map_err(ConnectError::TokenStore)?;
    }
    Ok(tokens.access_token)
}

/// The token endpoint says the refresh token or the client id is dead
/// (-08 §6.5): nothing but a new sign-in will work.
fn revoked(e: &OAuthError) -> bool {
    matches!(
        e,
        OAuthError::Token { status: 400..=499, error: Some(code), .. }
            if code == "invalid_grant" || code == "invalid_client"
    )
}

/// Where refresh tokens are kept: the OS keyring, else this process's
/// memory. Never in a file (-08 §9: not where other programs can read
/// it). A token that only made it to memory is lost when the app quits,
/// and the account then asks for a browser sign-in, which is the trade:
/// a sign-in rather than a long-lived token on disk.
///
/// Memory is read first: a token kept there is newer than whatever a
/// keyring that failed and came back still holds. Configs from before this
/// may have a plaintext copy in the config file (`refresh_token_plaintext`);
/// the first read moves it to the keyring or memory and deletes it.
pub(crate) struct Stored<B: Backing> {
    backing: B,
    memory: Mutex<HashMap<String, String>>,
}

/// The OS keyring and the config file, behind a trait so the policy above
/// can be tested without either.
pub(crate) trait Backing: Sync {
    fn keyring_get(&self, account_id: &str) -> Result<Option<String>, String>;
    fn keyring_set(&self, account_id: &str, token: &str) -> Result<(), String>;
    fn keyring_delete(&self, account_id: &str) -> Result<(), String>;
    /// The config file's leftover plaintext token, if any.
    fn legacy_get(&self, account_id: &str) -> Result<Option<String>, String>;
    fn legacy_clear(&self, account_id: &str) -> Result<(), String>;
}

/// The real thing, shared by every connect, sign-in save and config
/// resolve in the process.
pub(crate) static STORED: LazyLock<Stored<Os>> = LazyLock::new(|| Stored::new(Os));

impl<B: Backing> Stored<B> {
    pub(crate) fn new(backing: B) -> Self {
        Self {
            backing,
            memory: Mutex::default(),
        }
    }

    fn memory(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<B: Backing> RefreshTokenStore for Stored<B> {
    fn get(&self, account_id: &str) -> Result<Option<String>, String> {
        if let Some(token) = self.memory().get(account_id) {
            return Ok(Some(token.clone()));
        }
        let keyring = self.backing.keyring_get(account_id);
        if let Ok(Some(token)) = keyring {
            return Ok(Some(token));
        }
        match self.backing.legacy_get(account_id) {
            Ok(Some(token)) => {
                self.set(account_id, &token)?;
                Ok(Some(token))
            }
            // Nothing anywhere: signed out, unless the keyring couldn't say.
            _ => keyring,
        }
    }

    /// Always succeeds: the keyring, else memory. A plaintext copy left in
    /// the config file is deleted either way (it would be superseded).
    fn set(&self, account_id: &str, token: &str) -> Result<(), String> {
        match self.backing.keyring_set(account_id, token) {
            Ok(()) => {
                self.memory().remove(account_id);
            }
            Err(e) => {
                log::warn!(
                    "Keyring unavailable for OAuth ({e}); the sign-in for {account_id} is kept \
                     in memory only, and will be asked for again after a restart"
                );
                self.memory().insert(account_id.into(), token.into());
            }
        }
        if let Err(e) = self.backing.legacy_clear(account_id) {
            log::warn!("Couldn't delete the plaintext refresh token from the config file: {e}");
        }
        Ok(())
    }

    fn discard(&self, account_id: &str) -> Result<(), String> {
        self.memory().remove(account_id);
        let keyring = self.backing.keyring_delete(account_id);
        let file = self.backing.legacy_clear(account_id);
        match (keyring, file) {
            (Ok(()), Ok(())) => Ok(()),
            (Err(e), Ok(())) | (Ok(()), Err(e)) => Err(e),
            (Err(k), Err(f)) => Err(format!("{k}; {f}")),
        }
    }
}

/// The OS keyring and the config file.
pub(crate) struct Os;

impl Backing for Os {
    fn keyring_get(&self, account_id: &str) -> Result<Option<String>, String> {
        keyring::find_oauth_refresh(account_id)
    }
    fn keyring_set(&self, account_id: &str, token: &str) -> Result<(), String> {
        keyring::set_oauth_refresh(account_id, token)
    }
    fn keyring_delete(&self, account_id: &str) -> Result<(), String> {
        keyring::delete_oauth_refresh(account_id)
    }
    fn legacy_get(&self, account_id: &str) -> Result<Option<String>, String> {
        let Some(multi) = MultiAccountFileConfig::load()? else {
            return Ok(None);
        };
        Ok(multi
            .accounts
            .iter()
            .find(|a| a.id == account_id)
            .and_then(|a| match &a.auth {
                AuthBackend::OAuth {
                    refresh_token_plaintext,
                    ..
                } => refresh_token_plaintext.clone(),
                _ => None,
            }))
    }
    /// Writes the file only if it holds a plaintext token for the account.
    fn legacy_clear(&self, account_id: &str) -> Result<(), String> {
        let Some(mut multi) = MultiAccountFileConfig::load()? else {
            return Ok(());
        };
        let Some(AuthBackend::OAuth {
            refresh_token_plaintext: plaintext @ Some(_),
            ..
        }) = multi
            .accounts
            .iter_mut()
            .find(|a| a.id == account_id)
            .map(|a| &mut a.auth)
        else {
            return Ok(());
        };
        *plaintext = None;
        multi.save()
    }
}

#[cfg(test)]
#[path = "oauth_refresh_tests.rs"]
mod tests;
