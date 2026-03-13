use neverlight_mail_core::config::{
    new_account_id, AccountCapabilities, AuthBackend, FileAccountConfig, MultiAccountFileConfig,
};
use neverlight_mail_core::keyring;
use neverlight_mail_oauth::{exchange_code, AppInfo, OAuthFlow};

use super::ffi;

pub async fn ffi_oauth_start(
    jmap_url: String,
    redirect_uri: String,
) -> Result<ffi::FfiOAuthStartResult, String> {
    let app_info = AppInfo {
        client_name: "Neverlight Mail".to_string(),
        client_uri: "https://neverlight.dev".to_string(),
        software_id: "neverlight-mail".to_string(),
        software_version: "0.1.0".to_string(),
        redirect_uri: redirect_uri.clone(),
    };
    let flow = OAuthFlow::discover_and_register(
        &jmap_url,
        &app_info,
        "urn:ietf:params:jmap:mail urn:ietf:params:jmap:submission",
    )
    .await
    .map_err(|e| e.to_string())?;

    let auth_url = flow.authorization_url();

    Ok(ffi::FfiOAuthStartResult {
        auth_url,
        state: flow.state().to_string(),
        client_id: flow.client_id().to_string(),
        token_endpoint: flow.token_endpoint().to_string(),
        issuer: flow.issuer().to_string(),
        resource: flow.resource().to_string(),
        pkce_verifier: flow.pkce_verifier().to_string(),
    })
}

pub async fn ffi_oauth_exchange(
    token_endpoint: String,
    client_id: String,
    code: String,
    redirect_uri: String,
    pkce_verifier: String,
) -> Result<ffi::FfiTokenResult, String> {
    let token_set = exchange_code(
        &token_endpoint,
        &client_id,
        &code,
        &redirect_uri,
        &pkce_verifier,
    )
    .await
    .map_err(|e| e.to_string())?;

    Ok(ffi::FfiTokenResult {
        access_token: token_set.access_token,
        refresh_token: token_set.refresh_token,
    })
}

pub fn ffi_oauth_save_account(
    jmap_url: String,
    username: String,
    email: String,
    label: String,
    issuer: String,
    client_id: String,
    resource: String,
    token_endpoint: String,
    refresh_token: String,
) -> Result<(), String> {
    let account_id = new_account_id();

    // Store refresh token in keyring
    keyring::set_oauth_refresh(&account_id, &refresh_token)?;

    let label = if label.trim().is_empty() {
        username.clone()
    } else {
        label.trim().to_string()
    };

    let email_addresses: Vec<String> = email
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let fac = FileAccountConfig {
        id: account_id,
        label,
        jmap_url: jmap_url.trim().to_string(),
        username: username.trim().to_string(),
        auth: AuthBackend::OAuth {
            issuer,
            client_id,
            resource,
            token_endpoint,
            refresh_token_plaintext: None,
        },
        email_addresses,
        capabilities: AccountCapabilities::default(),
        max_messages_per_mailbox: None,
    };

    let mut multi = MultiAccountFileConfig::load()
        .ok()
        .flatten()
        .unwrap_or(MultiAccountFileConfig {
            accounts: Vec::new(),
        });

    if multi
        .accounts
        .iter()
        .any(|a| a.jmap_url == fac.jmap_url && a.username == fac.username)
    {
        return Err("Account already exists for this server/username".into());
    }

    multi.accounts.push(fac);
    multi.save()
}
