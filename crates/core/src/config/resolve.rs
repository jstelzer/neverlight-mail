//! Resolving configured accounts into runtime ones: environment variables
//! first, then the config file with its credentials, and what to ask the user
//! when that fails.

use super::account::{
    AccountConfig, AccountId, AuthMethod, DEFAULT_JMAP_SESSION_URL, ENV_ACCOUNT_ID,
};
use super::file::{
    AccountCapabilities, AuthBackend, FileAccountConfig, HistorySync, MultiAccountFileConfig,
};
use crate::keyring;

/// What the dialog needs to show when credentials can't be resolved automatically.
#[derive(Debug, Clone)]
pub enum ConfigNeedsInput {
    /// No config file exists — show full setup form.
    FullSetup,
    /// Config exists but token is missing from keyring.
    TokenOnly {
        account_id: AccountId,
        jmap_url: String,
        username: String,
        error: Option<String>,
    },
    /// OAuth refresh token is stale — need to redo the browser auth flow.
    /// Unlike `TokenOnly`, the user can't paste a token; they must go through
    /// the OAuth browser redirect again.
    OAuthReauth {
        account_id: AccountId,
        label: String,
        jmap_url: String,
        username: String,
        error: String,
    },
}

/// Per-account resolution failure — enough context for the UI to guide the fix.
#[derive(Debug, Clone)]
pub struct AccountResolutionError {
    pub account_id: AccountId,
    pub label: String,
    pub jmap_url: String,
    pub username: String,
    pub auth_backend: String,
    pub error: String,
}

/// Result of resolving all accounts, including partial failures.
#[derive(Debug)]
pub struct AccountResolution {
    /// Successfully resolved accounts.
    pub accounts: Vec<AccountConfig>,
    /// Accounts that failed to resolve, with per-account error details.
    pub failures: Vec<AccountResolutionError>,
}

/// Resolve all configured accounts.
///
/// Resolution order:
/// 1. Environment variables (`NEVERLIGHT_MAIL_JMAP_TOKEN` + `NEVERLIGHT_MAIL_USER`) → single env account
/// 2. Config file (`~/.config/neverlight-mail/config.json`) → multi-account with keyring
/// 3. Returns `Err(ConfigNeedsInput)` if UI input is needed
pub fn resolve_all_accounts() -> Result<Vec<AccountConfig>, ConfigNeedsInput> {
    accounts_or_input(resolve_all_accounts_detailed())
}

fn accounts_or_input(result: AccountResolution) -> Result<Vec<AccountConfig>, ConfigNeedsInput> {
    if !result.accounts.is_empty() {
        return Ok(result.accounts);
    }
    // All accounts failed — pick the most useful error for the UI
    if let Some(f) = result.failures.first() {
        if f.auth_backend == "oauth" {
            return Err(ConfigNeedsInput::OAuthReauth {
                account_id: f.account_id.clone(),
                label: f.label.clone(),
                jmap_url: f.jmap_url.clone(),
                username: f.username.clone(),
                error: f.error.clone(),
            });
        }
        return Err(ConfigNeedsInput::TokenOnly {
            account_id: f.account_id.clone(),
            jmap_url: f.jmap_url.clone(),
            username: f.username.clone(),
            error: Some(f.error.clone()),
        });
    }
    Err(ConfigNeedsInput::FullSetup)
}

/// Resolve all accounts, returning both successes and per-account failures.
///
/// Unlike `resolve_all_accounts`, this never returns `Err` — the caller gets
/// full visibility into which accounts resolved and which failed, and can
/// present targeted recovery UI per account.
pub fn resolve_all_accounts_detailed() -> AccountResolution {
    // 1. Env vars → single env account (JMAP token + user)
    if let Some(account) = account_from_env() {
        log::info!("Config loaded from environment variables");
        return AccountResolution {
            accounts: vec![account],
            failures: Vec::new(),
        };
    }

    // 2. Config file
    match MultiAccountFileConfig::load() {
        Ok(Some(multi)) => {
            let mut accounts = Vec::new();
            let mut failures = Vec::new();
            for fac in &multi.accounts {
                match resolve_account(fac) {
                    Ok(config) => accounts.push(config),
                    Err(e) => {
                        log::warn!(
                            "Failed to resolve credentials for account '{}': {}",
                            fac.label,
                            e,
                        );
                        failures.push(AccountResolutionError {
                            account_id: fac.id.clone(),
                            label: fac.label.clone(),
                            jmap_url: fac.jmap_url.clone(),
                            username: fac.username.clone(),
                            auth_backend: auth_backend_name(&fac.auth),
                            error: e,
                        });
                    }
                }
            }
            AccountResolution { accounts, failures }
        }
        Ok(None) => {
            log::info!("No config file found, need full setup");
            AccountResolution {
                accounts: Vec::new(),
                failures: Vec::new(),
            }
        }
        Err(e) => {
            log::warn!("Config file error: {}", e);
            AccountResolution {
                accounts: Vec::new(),
                failures: Vec::new(),
            }
        }
    }
}

/// Try to build an account from environment variables.
fn account_from_env() -> Option<AccountConfig> {
    let token = std::env::var("NEVERLIGHT_MAIL_JMAP_TOKEN").ok()?;
    let username = std::env::var("NEVERLIGHT_MAIL_USER").ok()?;
    let jmap_url = std::env::var("NEVERLIGHT_MAIL_JMAP_URL")
        .unwrap_or_else(|_| DEFAULT_JMAP_SESSION_URL.into());

    Some(AccountConfig {
        id: ENV_ACCOUNT_ID.to_string(),
        label: username.clone(),
        jmap_url,
        username,
        auth: AuthMethod::AppPassword { token },
        email_addresses: Vec::new(),
        capabilities: AccountCapabilities::default(),
        history_sync: HistorySync::Off,
    })
}

fn auth_backend_name(backend: &AuthBackend) -> String {
    match backend {
        AuthBackend::Keyring => "keyring".into(),
        AuthBackend::Plaintext { .. } => "plaintext".into(),
        AuthBackend::OAuth { .. } => "oauth".into(),
    }
}

/// Resolve a FileAccountConfig into a runtime AccountConfig.
fn resolve_account(fac: &FileAccountConfig) -> Result<AccountConfig, String> {
    match &fac.auth {
        AuthBackend::Plaintext { value } => {
            Ok(AccountConfig::from_file_account(fac, value.clone()))
        }
        AuthBackend::Keyring => {
            let token = keyring::get_password(&fac.username, &fac.jmap_url)?;
            Ok(AccountConfig::from_file_account(fac, token))
        }
        AuthBackend::OAuth {
            issuer,
            client_id,
            resource,
            token_endpoint,
            refresh_token_plaintext,
        } => {
            // Try keyring first, fall back to plaintext
            let refresh_token = keyring::get_oauth_refresh(&fac.id).or_else(|_| {
                refresh_token_plaintext
                    .clone()
                    .ok_or_else(|| "No refresh token in keyring or config".to_string())
            })?;
            Ok(AccountConfig::from_file_account_oauth(
                fac,
                issuer.clone(),
                client_id.clone(),
                token_endpoint.clone(),
                refresh_token,
                resource.clone(),
            ))
        }
    }
}

/// Resolve an app password token from an AuthBackend (legacy helper).
pub fn resolve_token(
    backend: &AuthBackend,
    username: &str,
    jmap_url: &str,
) -> Result<String, String> {
    match backend {
        AuthBackend::Plaintext { value } => Ok(value.clone()),
        AuthBackend::Keyring => keyring::get_password(username, jmap_url),
        AuthBackend::OAuth { .. } => Err("Cannot resolve app password from OAuth backend".into()),
    }
}

#[cfg(test)]
#[path = "resolve_tests.rs"]
mod tests;
