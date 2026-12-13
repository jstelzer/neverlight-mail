//! Accounts at run time: IDs, and an account's resolved configuration and
//! credentials, ready to connect with.

use super::file::{AccountCapabilities, FileAccountConfig, HistorySync};

pub type AccountId = String;

/// Default JMAP session URL used when no server URL is configured.
/// Fastmail is the default provider; frontends should let users override this.
pub const DEFAULT_JMAP_SESSION_URL: &str = "https://api.fastmail.com/jmap/session";

pub fn new_account_id() -> AccountId {
    uuid::Uuid::new_v4().to_string()
}

/// Synthetic ID for env-var-based accounts (stable across restarts).
pub(crate) const ENV_ACCOUNT_ID: &str = "env-account";

/// Runtime auth method — resolved from config + keyring at startup.
#[derive(Debug, Clone)]
pub enum AuthMethod {
    /// App password or bearer token (existing behavior).
    AppPassword { token: String },
    /// OAuth 2.0 with PKCE.
    OAuth {
        issuer: String,
        client_id: String,
        token_endpoint: String,
        refresh_token: String,
        /// Cached access token (short-lived, may be expired).
        access_token: Option<String>,
        /// Resource URL used during authorization.
        resource: String,
        /// What the sign-in was granted (#176); `None` from before it was kept.
        scope: Option<String>,
    },
}

#[derive(Debug, Clone)]
pub struct AccountConfig {
    pub id: AccountId,
    pub label: String,
    /// JMAP session URL.
    pub jmap_url: String,
    pub username: String,
    /// Resolved auth credentials.
    pub auth: AuthMethod,
    pub email_addresses: Vec<String>,
    pub capabilities: AccountCapabilities,
    pub history_sync: HistorySync,
}

impl AccountConfig {
    /// Convenience accessor for backward-compatible code paths.
    /// Returns the app password token, or the current access token for OAuth.
    pub fn token(&self) -> Option<&str> {
        match &self.auth {
            AuthMethod::AppPassword { token } => Some(token),
            AuthMethod::OAuth { access_token, .. } => access_token.as_deref(),
        }
    }

    /// Build an AccountConfig from a FileAccountConfig + resolved app-password token.
    pub fn from_file_account(fac: &FileAccountConfig, token: String) -> Self {
        Self::with_auth(fac, AuthMethod::AppPassword { token })
    }

    /// Build an AccountConfig from a FileAccountConfig + resolved OAuth credentials.
    pub fn from_file_account_oauth(
        fac: &FileAccountConfig,
        issuer: String,
        client_id: String,
        token_endpoint: String,
        refresh_token: String,
        resource: String,
        scope: Option<String>,
    ) -> Self {
        let auth = AuthMethod::OAuth {
            issuer,
            client_id,
            token_endpoint,
            refresh_token,
            access_token: None,
            resource,
            scope,
        };
        Self::with_auth(fac, auth)
    }

    fn with_auth(fac: &FileAccountConfig, auth: AuthMethod) -> Self {
        AccountConfig {
            id: fac.id.clone(),
            label: fac.label.clone(),
            jmap_url: fac.jmap_url.clone(),
            username: fac.username.clone(),
            auth,
            email_addresses: fac.email_addresses.clone(),
            capabilities: fac.capabilities.clone(),
            history_sync: fac.history_sync,
        }
    }
}
