//! Resolving configured accounts into runtime ones: environment variables
//! first, then the config file with its credentials, and what to ask the user
//! when that fails.

use super::account::{AccountConfig, AccountId, AuthMethod, DEFAULT_JMAP_SESSION_URL};
use super::environment;
use super::file::{
    AccountCapabilities, AuthBackend, FileAccountConfig, HistorySync, MultiAccountFileConfig,
};
use crate::engine::account_identity::Unconfirmed;
use crate::engine::clear_text;
use crate::engine::keyring::password_key;
use crate::engine::secrets::{APP_PASSWORDS, Issued, REFRESH_TOKENS, SecretStore};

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
    /// The sign-in works, but nothing says the mailbox it opens is this
    /// account's: ask, before anything of the account's goes there.
    ConfirmMailbox(Unconfirmed),
}

/// Per-account resolution failure — enough context for the UI to guide the fix.
#[derive(Debug, Clone)]
pub(crate) struct AccountResolutionError {
    pub account_id: AccountId,
    pub label: String,
    pub jmap_url: String,
    pub username: String,
    pub auth_backend: String,
    pub error: String,
}

/// Result of resolving all accounts, including partial failures.
#[derive(Debug)]
pub(crate) struct AccountResolution {
    /// Successfully resolved accounts.
    pub accounts: Vec<AccountConfig>,
    /// Accounts that failed to resolve, with per-account error details.
    pub failures: Vec<AccountResolutionError>,
}

/// Resolve all configured accounts.
///
/// Resolution order:
/// 1. Environment variables (`NEVERLIGHT_MAIL_JMAP_TOKEN` + `NEVERLIGHT_MAIL_USER`) → single env account
/// 2. Config file (`config.json` in the app's `home`) → multi-account with keyring
/// 3. Returns `Err(ConfigNeedsInput)` if UI input is needed
pub fn resolve_all_accounts() -> Result<Vec<AccountConfig>, ConfigNeedsInput> {
    accounts_or_input(resolve_all_accounts_detailed())
}

/// What `resolve_accounts` found.
#[derive(Debug)]
pub struct Resolved {
    /// The accounts that can sign in.
    pub accounts: Vec<AccountConfig>,
    /// What to ask the user, one for each account that can't.
    pub needs_input: Vec<ConfigNeedsInput>,
}

/// As `resolve_all_accounts`, but no account is left out without a word:
/// each one whose credential is missing says what it needs. Both lists are
/// empty if no account is set up.
pub fn resolve_accounts() -> Resolved {
    let result = resolve_all_accounts_detailed();
    Resolved {
        accounts: result.accounts,
        needs_input: result.failures.into_iter().map(needs).collect(),
    }
}

fn accounts_or_input(result: AccountResolution) -> Result<Vec<AccountConfig>, ConfigNeedsInput> {
    if !result.accounts.is_empty() {
        return Ok(result.accounts);
    }
    // All accounts failed: the first one's error is what the UI shows.
    Err(result
        .failures
        .into_iter()
        .next()
        .map_or(ConfigNeedsInput::FullSetup, needs))
}

/// What an account that didn't resolve needs from the user.
fn needs(failure: AccountResolutionError) -> ConfigNeedsInput {
    if failure.auth_backend == "oauth" {
        return ConfigNeedsInput::OAuthReauth {
            account_id: failure.account_id,
            label: failure.label,
            jmap_url: failure.jmap_url,
            username: failure.username,
            error: failure.error,
        };
    }
    ConfigNeedsInput::TokenOnly {
        account_id: failure.account_id,
        jmap_url: failure.jmap_url,
        username: failure.username,
        error: Some(failure.error),
    }
}

/// Resolve all accounts, returning both successes and per-account failures.
///
/// Unlike `resolve_all_accounts`, this never returns `Err` — the caller gets
/// full visibility into which accounts resolved and which failed, and can
/// present targeted recovery UI per account.
pub(crate) fn resolve_all_accounts_detailed() -> AccountResolution {
    // 1. Env vars → single env account (JMAP token + user)
    if let Some(account) = account_from_env() {
        log::info!("Config loaded from environment variables");
        return AccountResolution {
            accounts: vec![account],
            failures: Vec::new(),
        };
    }

    // 2. Config file, once no older version's secret is left in it
    if let Err(e) = clear_text::move_out() {
        log::warn!("Clear-text credentials are still in the config file: {e}");
    }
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
        id: environment::account_id(&jmap_url, &username),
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
        // `plaintext`: from an older version, and still in the file
        // (`clear_text`).
        AuthBackend::Plaintext { .. } | AuthBackend::Keyring => {
            let token = APP_PASSWORDS
                .get(&password_key(&fac.username, &fac.jmap_url))?
                .ok_or_else(|| "No token is stored".to_string())?;
            Ok(AccountConfig::from_file_account(fac, token))
        }
        AuthBackend::OAuth {
            issuer,
            client_id,
            resource,
            token_endpoint,
            scope,
            ..
        } => {
            // Signed out, it may never get to a refresh, which does this too.
            if let Err(e) = REFRESH_TOKENS.finish_discard(&fac.id) {
                log::warn!("Couldn't delete a refused refresh token: {e}");
            }
            let refresh_token = REFRESH_TOKENS
                .get(&fac.id)?
                .ok_or_else(|| "Signed out: no refresh token is stored".to_string())?;
            Ok(AccountConfig::from_file_account_oauth(
                fac,
                issuer.clone(),
                client_id.clone(),
                token_endpoint.clone(),
                Issued::token_in(&refresh_token),
                resource.clone(),
                scope.clone(),
            ))
        }
    }
}

#[cfg(test)]
#[path = "resolve_tests.rs"]
mod tests;
