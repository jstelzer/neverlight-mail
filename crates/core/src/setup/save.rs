//! Saving a signed-in account (`verify`): store its credential, write it
//! to the config file. Every app adds and re-authorizes accounts through
//! here, so token and browser sign-ins are saved the same way.

use std::path::Path;

use super::submit::{retire_old_token, store_token};
use super::verify::{Credential, OAuthGrant, Verified, VerifiedReauth};
use crate::engine::account_identity::{NewAccount, ensure_new};
use crate::engine::config::{
    AccountCapabilities, AccountId, FileAccountConfig, HistorySync, MultiAccountFileConfig,
    PasswordBackend, config_dir, new_account_id,
};
use crate::engine::secrets::{APP_PASSWORDS, REFRESH_TOKENS, SecretStore};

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
        Credential::Token { username, .. } => {
            let username = username.trim().to_string();
            (username.clone(), username)
        }
        Credential::OAuth(_) => (server_username.clone(), String::new()),
    };

    // Again: another app may have added it since the sign-in. Before its
    // credential is stored, and once more as it's saved.
    let new = NewAccount {
        jmap_url: &jmap_url,
        username: &typed,
        identity: Some(&identity),
    };
    let saved = MultiAccountFileConfig::load()?.unwrap_or_default();
    ensure_new(&saved.accounts, &new)?;

    let id = new_account_id();
    let auth = match sign_in.credential {
        Credential::Token { token, .. } => store_token(&username, &jmap_url, &token),
        Credential::OAuth(grant) => oauth_backend(&*REFRESH_TOKENS, &id, grant),
    };
    let label = match choices.label.trim() {
        "" => server_username,
        label => label.to_string(),
    };
    let account = FileAccountConfig {
        id: id.clone(),
        label,
        jmap_url: jmap_url.clone(),
        username: username.clone(),
        auth,
        email_addresses: addresses,
        capabilities: AccountCapabilities::default(),
        history_sync: choices.history_sync,
        server_identity: Some(identity.clone()),
    };
    keep_or_forget(&account, |multi| {
        ensure_new(&multi.accounts, &new)?;
        multi.accounts.push(account.clone());
        Ok(())
    })?;
    Ok(id)
}

/// Save a browser re-authorization that opened the account's own mailbox
/// (`verify_reauth`): the account keeps everything but its grant.
pub fn save_reauth(reauth: VerifiedReauth) -> Result<(), String> {
    save_reauth_in(&config_dir(), &*REFRESH_TOKENS, reauth)
}

fn save_reauth_in(
    dir: &Path,
    refresh_tokens: &dyn SecretStore,
    reauth: VerifiedReauth,
) -> Result<(), String> {
    let account_id = reauth.account_id.as_str();
    // Before the token replaces the one stored: the entry may have changed
    // since the check.
    let mut multi = MultiAccountFileConfig::load_in(dir)?.ok_or("No accounts are set up")?;
    let mut account = multi.account_mut(account_id)?.clone();
    reauth.check(&account)?;
    account.auth = oauth_backend(refresh_tokens, account_id, reauth.grant.clone());
    keep_or_forget_in(dir, &*APP_PASSWORDS, refresh_tokens, &account, |multi| {
        let current = multi.account_mut(account_id)?;
        reauth.check(current)?;
        current.auth = account.auth.clone();
        current.server_identity = Some(reauth.identity.clone());
        Ok(())
    })
}

/// Save `change`, which puts `account`'s just-stored credential to use. If
/// it can't be saved (the account was removed meanwhile), the credential
/// isn't left behind.
pub(super) fn keep_or_forget<T>(
    account: &FileAccountConfig,
    change: impl FnOnce(&mut MultiAccountFileConfig) -> Result<T, String>,
) -> Result<T, String> {
    let (passwords, tokens) = (&*APP_PASSWORDS, &*REFRESH_TOKENS);
    keep_or_forget_in(&config_dir(), passwords, tokens, account, change)
}

fn keep_or_forget_in<T>(
    dir: &Path,
    passwords: &dyn SecretStore,
    refresh_tokens: &dyn SecretStore,
    account: &FileAccountConfig,
    change: impl FnOnce(&mut MultiAccountFileConfig) -> Result<T, String>,
) -> Result<T, String> {
    MultiAccountFileConfig::update_in(dir, change).inspect_err(|_| {
        // Unreadable: it can't say whether the credential is in use.
        if let Ok(saved) = MultiAccountFileConfig::load_in(dir) {
            let accounts = saved.unwrap_or_default().accounts;
            forget_unused(passwords, refresh_tokens, &accounts, account);
        }
    })
}

/// Discard the credential stored for `account`, unless one of the `saved`
/// accounts signs in with it.
fn forget_unused(
    passwords: &dyn SecretStore,
    refresh_tokens: &dyn SecretStore,
    saved: &[FileAccountConfig],
    account: &FileAccountConfig,
) {
    match account.auth {
        PasswordBackend::Keyring | PasswordBackend::Plaintext { .. } => {
            retire_old_token(passwords, saved, account);
        }
        PasswordBackend::OAuth { .. } if saved.iter().any(|a| a.id == account.id) => {}
        PasswordBackend::OAuth { .. } => {
            if let Err(e) = refresh_tokens.discard(&account.id) {
                log::warn!("Couldn't delete the sign-in of an account that wasn't saved: {e}");
            }
        }
    }
}

/// The refresh token goes to the keyring, else memory, never the config
/// file (`secrets`).
fn oauth_backend(
    refresh_tokens: &dyn SecretStore,
    account_id: &str,
    grant: OAuthGrant,
) -> PasswordBackend {
    // Infallible: memory takes what the keyring won't.
    let _ = refresh_tokens.set(account_id, &grant.refresh_token);
    PasswordBackend::OAuth {
        issuer: grant.issuer,
        client_id: grant.client_id,
        resource: grant.resource,
        token_endpoint: grant.token_endpoint,
        scope: Some(grant.scope),
        refresh_token_plaintext: None,
    }
}

#[cfg(test)]
#[path = "save_tests.rs"]
mod tests;
