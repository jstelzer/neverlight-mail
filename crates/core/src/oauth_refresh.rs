//! Refreshing an OAuth account's access token, as
//! draft-ietf-mailmaint-oauth-public-08 §6.4 and §6.5 ask:
//!
//! - one refresh at a time per account, so two connects never present the
//!   same refresh token, one of them just superseded (which a server may
//!   take as theft and answer by revoking the whole sign-in). Within a
//!   process by a lock per account; across processes (two copies of an app
//!   on one keyring entry, #174) by a lock file where the store says
//!   (`SecretStore::lock_dir`);
//! - the refresh token read from where it's stored now, not from the copy
//!   loaded at startup, which a refresh since may have superseded;
//! - a new refresh token stored before the access token is used, and only
//!   over the token it replaces: a sign-in doesn't wait for a renewal, and
//!   one made while a renewal waited stays (#277, `tla/Auth.tla`). The look
//!   and the store are one step (`SecretStore::lock`);
//! - a refresh token the server refused (`invalid_grant`, `invalid_client`)
//!   discarded, so the account asks for a new sign-in instead of trying it
//!   again; but only if it's still the stored one. If another was stored
//!   meanwhile (a sign-in, or a process that didn't take the lock), that one
//!   is tried instead, and never discarded for the old one's refusal.
//!
//! The token is kept by `secrets::REFRESH_TOKENS` (the keyring, else
//! memory, never a file); tests use their own store.

use std::collections::HashMap;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use neverlight_mail_oauth::{OAuthError, ScopeRequest, TokenSet};

use crate::engine::config::open_lock_file;
use crate::engine::error::ConnectError;
use crate::engine::oauth_scopes::OAUTH_SCOPE;
use crate::engine::secrets::{BareGrant, Issued, IssuedTo, Kept, SecretStore};

/// What a refresh needs from the account's OAuth config, as the caller read
/// it. Only the id is relied on: a sign-in since then may have changed the
/// rest, and each stored token carries its own (`to_send`).
pub(crate) struct Grant<'a> {
    pub(crate) account_id: &'a str,
    pub(crate) token_endpoint: &'a str,
    pub(crate) client_id: &'a str,
    pub(crate) resource: &'a str,
    /// What the sign-in was granted (#176): asked for again, so a renewal
    /// keeps it. `None`: mail only.
    pub(crate) scope: Option<&'a str>,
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

/// How long to wait for another process renewing the account: its token
/// request gives up after 30 s, and then it stores and lets go.
const OTHER_PROCESS_WAIT: Duration = Duration::from_secs(60);

/// How often to look whether the other process is done.
const OTHER_PROCESS_POLL: Duration = Duration::from_millis(50);

/// Refresh the account's access token and return it, once its new refresh
/// token, if any, is stored.
pub(crate) async fn refresh(
    grant: &Grant<'_>,
    store: &(impl SecretStore + ?Sized),
) -> Result<Fresh, ConnectError> {
    let lock = account_lock(grant.account_id);
    let _one_at_a_time = lock.lock().await;
    // After this process's lock, so this process never waits on itself.
    let _other_processes = match store.lock_dir() {
        Some(dir) => Some(other_processes(&dir, grant.account_id).await?),
        None => None,
    };

    if let Err(e) = store.finish_discard(grant.account_id) {
        log::warn!("Couldn't delete a refused refresh token: {e}");
    }
    let mut current = to_send(store, grant)
        .map_err(ConnectError::TokenStore)?
        .ok_or(ConnectError::SignedOut)?;

    log::info!("Refreshing OAuth token for account {}", grant.account_id);
    let tokens = match renew(&current.issued).await {
        Ok(tokens) => tokens,
        Err(e) => match stored_since(store, grant, &current, &e) {
            Some(newer) => {
                log::info!("A newer refresh token was stored meanwhile; trying it");
                current = newer;
                renew(&current.issued)
                    .await
                    .map_err(|e| give_up(store, grant.account_id, &current.secret, e))?
            }
            None => return Err(give_up(store, grant.account_id, &current.secret, e)),
        },
    };

    let ToSend { secret, issued } = current;
    let rotated = tokens
        .refresh_token
        .as_ref()
        .is_some_and(|new| *new != issued.token);
    let renewed = Issued {
        token: tokens.refresh_token.unwrap_or(issued.token),
        grant: issued.grant,
    };
    let new = renewed.secret().map_err(ConnectError::TokenStore)?;
    if new != secret {
        match store_over(store, grant.account_id, &secret, &new) {
            // Only its grant is new; what's stored still works.
            Err(e) if !rotated => log::warn!("Couldn't store the token's grant with it: {e}"),
            stored => stored?,
        }
    }
    Ok(Fresh {
        access_token: tokens.access_token,
        expires_in: tokens.expires_in,
    })
}

/// Store `new` only if `current`, the token it replaces, is still the
/// stored one. Anything else got there while the renewal waited: a sign-in
/// (setup's re-auth, the Masked Email offer), which stays, or nothing, the
/// account removed, which isn't written back. Either way the renewal's
/// access token still works for now.
fn store_over(
    store: &(impl SecretStore + ?Sized),
    account_id: &str,
    current: &str,
    new: &str,
) -> Result<(), ConnectError> {
    let _held_still = match store.lock(account_id) {
        Ok(held) => held,
        Err(e) if store.keep_for_now(account_id, current, new) => {
            log::warn!("Couldn't store the new refresh token yet: {e}");
            return Ok(());
        }
        Err(e) => return Err(ConnectError::TokenStore(e)),
    };
    let stored = store
        .rotate(account_id, current, new)
        .map_err(ConnectError::TokenStore)?;
    if !stored {
        log::info!(
            "The stored refresh token changed while it was renewed (a sign-in, or the account \
             removed); not storing over it"
        );
        return Ok(());
    }
    // Removed between that look and the write (#306, `tla/Removal.tla`): a
    // removal takes the account out of the config before it discards the
    // token, so either its discard is still to come, or this sees the account
    // gone.
    if !store.account_exists(account_id) {
        log::info!("The account was removed while its token was renewed; discarding it");
        store
            .discard(account_id)
            .map_err(ConnectError::TokenStore)?;
    }
    Ok(())
}

/// The token a refresh sends, and what's stored for it.
struct ToSend {
    secret: String,
    issued: Issued,
}

/// The stored token with the grant it was issued to, which decides where it's
/// sent and as which client. `None`: there's none, or nothing says which grant
/// goes with it, so it stays where it is and the user signs in.
fn to_send(
    store: &(impl SecretStore + ?Sized),
    grant: &Grant<'_>,
) -> Result<Option<ToSend>, String> {
    let account_id = grant.account_id;
    let _held_still = store.lock(account_id)?;
    let Some(secret) = store.get(account_id)? else {
        return Ok(None);
    };
    match Issued::read(&secret) {
        Kept::WithGrant(issued) => return Ok(Some(ToSend { secret, issued })),
        Kept::Garbled => {
            log::warn!("The refresh token stored for {account_id} can't be read; sign in again");
            return Ok(None);
        }
        Kept::Bare => {}
    }
    // From an older version. One with its grant is safe to send, and newer.
    let others = match store.others(account_id, &secret) {
        Ok(others) => others,
        // It may hold another one, and may stay locked: ask.
        Err(e) => {
            log::warn!("Can't tell which sign-in {account_id}'s token is from: {e}");
            return Ok(None);
        }
    };
    let with_grant = others.iter().find_map(|other| match Issued::read(other) {
        Kept::WithGrant(issued) => Some(ToSend {
            secret: other.clone(),
            issued,
        }),
        Kept::Bare | Kept::Garbled => None,
    });
    if let Some(chosen) = with_grant {
        store.set_aside(account_id, &secret, &chosen.secret);
        return Ok(Some(chosen));
    }
    let saved = match store.bare_grant(account_id)? {
        BareGrant::Saved(saved) if others.is_empty() => saved,
        BareGrant::AsAsked => IssuedTo {
            token_endpoint: grant.token_endpoint.into(),
            client_id: grant.client_id.into(),
            resource: grant.resource.into(),
            scope: grant.scope.map(str::to_owned),
        },
        BareGrant::Saved(_) | BareGrant::Unknown => {
            log::warn!("Nothing says which sign-in {account_id}'s token is from; sign in again");
            return Ok(None);
        }
    };
    let issued = Issued {
        token: secret.clone(),
        grant: saved,
    };
    Ok(Some(ToSend { secret, issued }))
}

async fn renew(issued: &Issued) -> Result<TokenSet, OAuthError> {
    let grant = &issued.grant;
    neverlight_mail_oauth::refresh_access_token(
        &grant.token_endpoint,
        &grant.client_id,
        &issued.token,
        ScopeRequest {
            required: OAUTH_SCOPE,
            optional: grant.scope.as_deref().unwrap_or_default(),
        },
        &grant.resource,
    )
    .await
}

/// After `refused` was refused as dead: the token stored now, if it isn't
/// that one (stored since it was read).
fn stored_since(
    store: &(impl SecretStore + ?Sized),
    grant: &Grant<'_>,
    refused: &ToSend,
    e: &OAuthError,
) -> Option<ToSend> {
    if !revoked(e) {
        return None;
    }
    to_send(store, grant)
        .ok()
        .flatten()
        .filter(|now| now.issued.token != refused.issued.token)
}

/// The refresh failed. A dead token is discarded, so the account asks for
/// a new sign-in, but only if it's still the stored one: a newer one stored
/// meanwhile is someone else's renewal or sign-in, and stays.
fn give_up(
    store: &(impl SecretStore + ?Sized),
    account_id: &str,
    refused: &str,
    e: OAuthError,
) -> ConnectError {
    if revoked(&e) {
        // First: without the lock it can't be deleted, but isn't sent again.
        store.never_use(account_id, refused);
        let discarded = store
            .lock(account_id)
            .and_then(|_held_still| store.discard_refused(account_id, refused));
        if let Err(why) = discarded {
            log::warn!("Couldn't discard the refused refresh token: {why}");
        }
    }
    ConnectError::Refresh(e)
}

/// The account's lock file in `dir`, locked: another process renewing the
/// same account's token (sharing its keyring entry) finishes first, and
/// this one then reads what it stored. Released when dropped.
async fn other_processes(dir: &Path, account_id: &str) -> Result<File, ConnectError> {
    let fail = |e: std::io::Error| ConnectError::TokenStore(format!("lock the renewal: {e}"));
    let file = open_lock_file(&lock_path(dir, account_id)).map_err(fail)?;
    let give_up_at = Instant::now() + OTHER_PROCESS_WAIT;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if Instant::now() < give_up_at => {
                tokio::time::sleep(OTHER_PROCESS_POLL).await;
            }
            Err(TryLockError::WouldBlock) => {
                return Err(ConnectError::TokenStore(
                    "another process has been renewing this account's sign-in for a minute".into(),
                ));
            }
            Err(TryLockError::Error(e)) => return Err(fail(e)),
        }
    }
}

/// The account's lock file: its id, kept to characters any file system
/// takes.
fn lock_path(dir: &Path, account_id: &str) -> PathBuf {
    let name: String = account_id
        .chars()
        .map(|c| match c.is_ascii_alphanumeric() || c == '-' {
            true => c,
            false => '_',
        })
        .collect();
    dir.join(format!("oauth-refresh-{name}.lock"))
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

#[cfg(test)]
#[path = "oauth_refresh_store_tests.rs"]
mod store_tests;
