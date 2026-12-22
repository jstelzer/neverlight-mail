//! Renewing an OAuth access token before it expires (draft -08 §6.3).
//!
//! Waiting for a request to fail with 401 means an error, a reconnect and
//! a fresh session in the middle of whatever the user was doing. Instead,
//! the client knows when its token runs out, and a request in the last
//! stretch of its lifetime (the last tenth, at most 5 minutes) refreshes
//! first. Only a request does: an account nobody is using doesn't refresh
//! just to keep its token current, as -08 asks.
//!
//! The refresh is `oauth_refresh::refresh`, so it's one at a time per
//! account and stores the new refresh token before the access token is
//! used. A failed renewal isn't an error here: the request goes with the
//! token it has, which may still work; if it doesn't, the 401 reconnects,
//! and connecting refreshes. It's tried again a minute later.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::JmapClient;
use crate::engine::oauth_refresh::{Grant, refresh};
use crate::engine::secrets::SecretStore;

/// The most a token is renewed before it expires.
const MARGIN: Duration = Duration::from_secs(300);
/// After a failed renewal, how long until the next try.
const RETRY_AFTER: Duration = Duration::from_secs(60);

/// What renewing needs: the account's OAuth grant, where its refresh token
/// is kept, and when to renew.
pub(crate) struct Renewal {
    account_id: String,
    token_endpoint: String,
    client_id: String,
    resource: String,
    scope: Option<String>,
    store: &'static (dyn SecretStore + 'static),
    /// When the next request should renew first.
    due_at: Mutex<Instant>,
    /// Held while renewing, so requests that find it due together renew once.
    renewing: tokio::sync::Mutex<()>,
}

impl std::fmt::Debug for Renewal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Renewal({})", self.account_id)
    }
}

/// When to renew a token that lasts `expires_in` seconds from `now`.
pub(crate) fn due_at(now: Instant, expires_in: u64) -> Instant {
    let lifetime = Duration::from_secs(expires_in);
    now + lifetime - MARGIN.min(lifetime / 10)
}

impl Renewal {
    /// For a token just issued, lasting `expires_in` seconds.
    pub(crate) fn after(
        grant: &Grant<'_>,
        store: &'static (dyn SecretStore + 'static),
        expires_in: u64,
    ) -> Self {
        Self {
            account_id: grant.account_id.into(),
            token_endpoint: grant.token_endpoint.into(),
            client_id: grant.client_id.into(),
            resource: grant.resource.into(),
            scope: grant.scope.map(str::to_owned),
            store,
            due_at: Mutex::new(due_at(Instant::now(), expires_in)),
            renewing: tokio::sync::Mutex::new(()),
        }
    }

    fn due(&self) -> bool {
        Instant::now() >= *self.due_at.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_due_at(&self, at: Instant) {
        *self.due_at.lock().unwrap_or_else(PoisonError::into_inner) = at;
    }

    #[cfg(test)]
    pub(crate) fn make_due(&self) {
        self.set_due_at(Instant::now());
    }
}

impl JmapClient {
    /// Atomically swap the auth header value (e.g. after token refresh).
    pub async fn set_auth(&self, new_auth: String) {
        *self.auth.write().await = new_auth;
    }

    /// The auth header for the next request. An OAuth access token close
    /// to expiring is renewed first (below).
    pub async fn auth_header(&self) -> String {
        self.renew_if_due().await;
        self.auth.read().await.clone()
    }

    /// Renew the access token as `renewal` says.
    pub(crate) fn with_renewal(mut self, renewal: Renewal) -> Self {
        self.renewal = Some(std::sync::Arc::new(renewal));
        self
    }

    /// Renew the access token if it's close to expiring.
    async fn renew_if_due(&self) {
        let Some(renewal) = &self.renewal else {
            return;
        };
        if !renewal.due() {
            return;
        }
        let _one = renewal.renewing.lock().await;
        if !renewal.due() {
            return; // Another request just renewed it.
        }
        let grant = Grant {
            account_id: &renewal.account_id,
            token_endpoint: &renewal.token_endpoint,
            client_id: &renewal.client_id,
            resource: &renewal.resource,
            scope: renewal.scope.as_deref(),
        };
        match refresh(&grant, renewal.store).await {
            Ok(fresh) => {
                self.set_auth(format!("Bearer {}", fresh.access_token))
                    .await;
                renewal.set_due_at(due_at(Instant::now(), fresh.expires_in));
                log::info!("Renewed the access token for {}", renewal.account_id);
            }
            Err(e) => {
                log::warn!(
                    "Couldn't renew the access token for {} ({e}); using the current one",
                    renewal.account_id
                );
                renewal.set_due_at(Instant::now() + RETRY_AFTER);
            }
        }
    }
}

/// What another process on this device needs to make its own requests with
/// this account's current credential (#365: the iOS notification extension
/// asking where new mail went). Read-only: it never renews, so an OAuth
/// access token stops being used at `valid_until`; the refresh token stays
/// with this client.
#[derive(Clone, PartialEq, Eq)]
pub struct Access {
    pub api_url: String,
    /// The account's id on its server.
    pub account_id: String,
    /// The `Authorization` header's value.
    pub authorization: String,
    /// When to stop using it: when this client would renew an OAuth access
    /// token, a few minutes before it expires; `None` for a credential that
    /// doesn't expire.
    pub valid_until: Option<jiff::Timestamp>,
}

/// Never the credential itself.
impl std::fmt::Debug for Access {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Access")
            .field("api_url", &self.api_url)
            .field("account_id", &self.account_id)
            .field("authorization", &"…")
            .field("valid_until", &self.valid_until)
            .finish()
    }
}

impl JmapClient {
    /// The current credential, renewed first if it's due, for another
    /// process to use as it is ([`Access`]).
    pub async fn access(&self) -> Access {
        let authorization = self.auth_header().await;
        let valid_until = self.renewal.as_ref().map(|renewal| {
            let due = *renewal
                .due_at
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let left = due.saturating_duration_since(Instant::now());
            let left = jiff::SignedDuration::try_from(left).unwrap_or(jiff::SignedDuration::ZERO);
            jiff::Timestamp::now()
                .saturating_add(left)
                .unwrap_or_else(|_| jiff::Timestamp::now())
        });
        let api_url = self
            .endpoints
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .api_url
            .clone();
        Access {
            api_url,
            account_id: self.account_id.clone(),
            authorization,
            valid_until,
        }
    }
}

#[cfg(test)]
#[path = "renewal_tests.rs"]
mod tests;
