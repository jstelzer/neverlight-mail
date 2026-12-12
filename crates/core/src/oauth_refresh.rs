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
//! The token is kept by `secrets::REFRESH_TOKENS` (the keyring, else
//! memory, never a file); tests use their own store.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use neverlight_mail_oauth::OAuthError;

use crate::engine::error::ConnectError;
use crate::engine::secrets::SecretStore;
use crate::engine::session::OAUTH_SCOPE;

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

/// A refreshed access token.
pub(crate) struct Fresh {
    pub(crate) access_token: String,
    /// Its lifetime in seconds, as the server said (3600 if it didn't).
    pub(crate) expires_in: u64,
}

/// Never prints the token (-08 §9).
impl std::fmt::Debug for Fresh {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Fresh {{ expires_in: {} }}", self.expires_in)
    }
}

/// Refresh the account's access token and return it, once its new refresh
/// token, if any, is stored.
pub(crate) async fn refresh(
    grant: &Grant<'_>,
    store: &(impl SecretStore + ?Sized),
) -> Result<Fresh, ConnectError> {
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
    Ok(Fresh {
        access_token: tokens.access_token,
        expires_in: tokens.expires_in,
    })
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

#[cfg(test)]
#[path = "oauth_refresh_tests.rs"]
mod tests;
