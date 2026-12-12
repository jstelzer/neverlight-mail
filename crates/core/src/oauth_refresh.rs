//! Refreshing an OAuth account's access token, as
//! draft-ietf-mailmaint-oauth-public-08 §6.4 and §6.5 ask:
//!
//! - one refresh at a time per account, so two connects never present the
//!   same refresh token, one of them just superseded (which a server may
//!   take as theft and answer by revoking the whole sign-in);
//! - the refresh token read from where it's stored now, not from the copy
//!   loaded at startup, which a refresh since may have superseded;
//! - a new refresh token stored before the access token is used: if it
//!   can't be, the access token isn't used and the refresh fails (try again
//!   later; the server returns the same new token for the old one meanwhile);
//! - a refresh token the server refused (`invalid_grant`, `invalid_client`)
//!   discarded, so the account asks for a new sign-in instead of trying it
//!   again.
//!
//! Tokens are stored in the OS keyring, else in the config file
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

/// The OS keyring, else the config file's plaintext fallback
/// (`refresh_token_plaintext`), for when the keyring can't be used.
pub(crate) struct Stored;

impl RefreshTokenStore for Stored {
    fn get(&self, account_id: &str) -> Result<Option<String>, String> {
        match keyring::find_oauth_refresh(account_id) {
            Ok(Some(token)) => Ok(Some(token)),
            Ok(None) => plaintext(account_id),
            // The keyring can't be read: the fallback may hold it.
            Err(keyring_error) => match plaintext(account_id) {
                Ok(Some(token)) => Ok(Some(token)),
                _ => Err(keyring_error),
            },
        }
    }

    fn set(&self, account_id: &str, token: &str) -> Result<(), String> {
        match keyring::set_oauth_refresh(account_id, token) {
            Ok(()) => {
                // A plaintext copy would now be superseded: drop it.
                if let Err(e) = set_plaintext(account_id, None) {
                    log::warn!("Couldn't clear the plaintext refresh token: {e}");
                }
                Ok(())
            }
            Err(keyring_error) => {
                log::warn!("Keyring unavailable for OAuth ({keyring_error}), using plaintext");
                set_plaintext(account_id, Some(token))
                    .map_err(|e| format!("{keyring_error}; and the config file: {e}"))
            }
        }
    }

    fn discard(&self, account_id: &str) -> Result<(), String> {
        let keyring = keyring::delete_oauth_refresh(account_id);
        let file = set_plaintext(account_id, None);
        match (keyring, file) {
            (Ok(()), Ok(())) => Ok(()),
            (Err(e), Ok(())) | (Ok(()), Err(e)) => Err(e),
            (Err(k), Err(f)) => Err(format!("{k}; {f}")),
        }
    }
}

/// The config file's plaintext refresh token for the account, if any.
fn plaintext(account_id: &str) -> Result<Option<String>, String> {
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

/// Set (or, with `None`, clear) the config file's plaintext refresh token.
/// Doesn't write the file when nothing changes.
fn set_plaintext(account_id: &str, token: Option<&str>) -> Result<(), String> {
    let Some(mut multi) = MultiAccountFileConfig::load()? else {
        return match token {
            Some(_) => Err("no config file".into()),
            None => Ok(()),
        };
    };
    let Some(AuthBackend::OAuth {
        refresh_token_plaintext,
        ..
    }) = multi
        .accounts
        .iter_mut()
        .find(|a| a.id == account_id)
        .map(|a| &mut a.auth)
    else {
        return match token {
            Some(_) => Err(format!("no OAuth account {account_id} in the config file")),
            None => Ok(()),
        };
    };
    let token = token.map(str::to_owned);
    if *refresh_token_plaintext == token {
        return Ok(());
    }
    *refresh_token_plaintext = token;
    multi.save()
}

#[cfg(test)]
#[path = "oauth_refresh_tests.rs"]
mod tests;
