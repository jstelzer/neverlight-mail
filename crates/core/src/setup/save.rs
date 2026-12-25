//! Saving a signed-in account (`verify`): store its credential, write it
//! to the config file. Every app adds and re-authorizes accounts through
//! here, so token and browser sign-ins are saved the same way.

use std::path::Path;

use super::verify::{Credential, OAuthGrant, Verified, VerifiedReauth};
use crate::engine::account_identity::{NewAccount, ensure_new};
use crate::engine::config::{
    AccountCapabilities, AccountId, FileAccountConfig, HistorySync, MultiAccountFileConfig,
    PasswordBackend, config_dir, new_account_id,
};
use crate::engine::keyring::password_key;
use crate::engine::secrets::{
    APP_PASSWORDS, Issued, IssuedTo, REFRESH_TOKENS, SecretStore, store_for,
};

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
    let (store, key, secret, auth): (&dyn SecretStore, _, _, _) = match sign_in.credential {
        Credential::Token { token, .. } => (
            &*APP_PASSWORDS,
            password_key(&username, &jmap_url),
            token,
            PasswordBackend::Keyring,
        ),
        Credential::OAuth(grant) => {
            let auth = oauth_backend(&grant);
            (&*REFRESH_TOKENS, id.clone(), refresh_secret(&grant)?, auth)
        }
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
    store_for(store, &key, &secret, || {
        MultiAccountFileConfig::update(|multi| {
            ensure_new(&multi.accounts, &new)?;
            multi.accounts.push(account.clone());
            Ok(())
        })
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
    reauth.check(multi.account_mut(account_id)?)?;
    store_for(
        refresh_tokens,
        account_id,
        &refresh_secret(&reauth.grant)?,
        || {
            MultiAccountFileConfig::update_in(dir, |multi| {
                let current = multi.account_mut(account_id)?;
                reauth.check(current)?;
                current.auth = oauth_backend(&reauth.grant);
                current.server_identity = Some(reauth.identity.clone());
                Ok(())
            })
        },
    )
}

/// What's stored of a grant: its refresh token, with what it was issued to.
fn refresh_secret(grant: &OAuthGrant) -> Result<String, String> {
    let issued = Issued {
        token: grant.refresh_token.clone(),
        grant: IssuedTo {
            token_endpoint: grant.token_endpoint.clone(),
            client_id: grant.client_id.clone(),
            resource: grant.resource.clone(),
            scope: Some(grant.scope.clone()),
        },
    };
    issued.secret()
}

/// What the config file keeps of a grant: not its tokens.
fn oauth_backend(grant: &OAuthGrant) -> PasswordBackend {
    PasswordBackend::OAuth {
        issuer: grant.issuer.clone(),
        client_id: grant.client_id.clone(),
        resource: grant.resource.clone(),
        token_endpoint: grant.token_endpoint.clone(),
        scope: Some(grant.scope.clone()),
        refresh_token_plaintext: None,
        tokens_carry_grant: true,
    }
}

#[cfg(test)]
#[path = "save_tests.rs"]
mod tests;
