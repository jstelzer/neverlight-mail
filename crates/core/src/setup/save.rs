//! Saving a signed-in account (`verify`): store its credential, write it
//! to the config file. Every app adds and re-authorizes accounts through
//! here, so token and browser sign-ins are saved the same way.

use super::submit::store_token;
use super::verify::{Credential, OAuthGrant, Verified};
use crate::engine::account_identity::{NewAccount, ensure_new};
use crate::engine::config::{
    AccountCapabilities, AccountId, FileAccountConfig, HistorySync, MultiAccountFileConfig,
    PasswordBackend, new_account_id,
};
use crate::engine::keyring;

/// What the user chose on the confirm step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountChoices {
    /// Empty means the server's username.
    pub label: String,
    /// From addresses, the first the default. At least one.
    pub addresses: Vec<String>,
    pub history_sync: HistorySync,
}

/// Save a signed-in account. Returns its id.
pub fn save_new_account(verified: Verified, choices: AccountChoices) -> Result<AccountId, String> {
    let addresses: Vec<String> = choices
        .addresses
        .iter()
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty())
        .collect();
    if addresses.is_empty() {
        return Err("Enter the address you send mail as".into());
    }
    if let HistorySync::On {
        max_per_mailbox: Some(0),
    } = choices.history_sync
    {
        return Err("History sync limit must be at least 1".into());
    }
    let Verified {
        sign_in,
        identity,
        username: server_username,
        ..
    } = verified;
    let jmap_url = sign_in.jmap_url;
    let (username, typed) = match &sign_in.credential {
        Credential::Token { username, .. } => (username.trim().to_string(), username.trim()),
        Credential::OAuth(_) => (server_username.clone(), ""),
    };

    let mut multi = MultiAccountFileConfig::load()?.unwrap_or_default();
    // Again: another app may have added it since the sign-in.
    let new = NewAccount {
        jmap_url: &jmap_url,
        username: typed,
        identity: Some(&identity),
    };
    ensure_new(&multi.accounts, &new)?;

    let id = new_account_id();
    let auth = match sign_in.credential {
        Credential::Token { token, .. } => store_token(&username, &jmap_url, &token),
        Credential::OAuth(grant) => oauth_backend(&id, grant),
    };
    let label = match choices.label.trim() {
        "" => server_username,
        label => label.to_string(),
    };
    multi.accounts.push(FileAccountConfig {
        id: id.clone(),
        label,
        jmap_url,
        username,
        auth,
        email_addresses: addresses,
        capabilities: AccountCapabilities::default(),
        history_sync: choices.history_sync,
        server_identity: Some(identity),
    });
    multi
        .save()
        .map_err(|e| format!("Failed to save config: {e}"))?;
    Ok(id)
}

/// Save a browser re-authorization: the account keeps everything but its
/// grant.
pub fn save_reauth(account_id: &str, grant: OAuthGrant) -> Result<(), String> {
    let mut multi = MultiAccountFileConfig::load()?.ok_or("No accounts are set up")?;
    let Some(account) = multi.accounts.iter_mut().find(|a| a.id == account_id) else {
        return Err("Account not found in config".into());
    };
    account.auth = oauth_backend(account_id, grant);
    multi
        .save()
        .map_err(|e| format!("Failed to save config: {e}"))
}

/// The refresh token in the keyring, else in the config file.
fn oauth_backend(account_id: &str, grant: OAuthGrant) -> PasswordBackend {
    let refresh_token_plaintext = match keyring::set_oauth_refresh(account_id, &grant.refresh_token)
    {
        Ok(()) => None,
        Err(e) => {
            log::warn!("Keyring unavailable for OAuth ({e}), using plaintext");
            Some(grant.refresh_token)
        }
    };
    PasswordBackend::OAuth {
        issuer: grant.issuer,
        client_id: grant.client_id,
        resource: grant.resource,
        token_endpoint: grant.token_endpoint,
        refresh_token_plaintext,
    }
}
