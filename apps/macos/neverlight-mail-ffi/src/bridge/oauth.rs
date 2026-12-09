use neverlight_mail_core::config::{
    new_account_id, AccountCapabilities, AuthBackend, FileAccountConfig, HistorySync,
    MultiAccountFileConfig,
};
use neverlight_mail_core::keyring;
use neverlight_mail_oauth::{
    discover_oauth_metadata, exchange_code, generate_code_verifier, pkce_challenge_s256, AppInfo,
    OAuthFlow, TokenSet,
};

use super::ffi;

fn pct_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push('%');
                out.push(char::from(b"0123456789ABCDEF"[(b >> 4) as usize]));
                out.push(char::from(b"0123456789ABCDEF"[(b & 0x0F) as usize]));
            }
        }
    }
    out
}

pub async fn ffi_oauth_start(
    jmap_url: String,
    redirect_uri: String,
) -> Result<ffi::FfiOAuthStartResult, String> {
    let app_info = AppInfo {
        client_name: "Neverlight Mail".to_string(),
        client_uri: "https://neverlight.com".to_string(),
        software_id: "neverlight-mail".to_string(),
        software_version: env!("CARGO_PKG_VERSION").to_string(),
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

    token_result(token_set)
}

/// Convert an exchanged token set for Swift. Must not panic: a panic would
/// unwind across the FFI boundary and abort the app. Without a refresh token
/// the account can't reconnect, so it's an error, not something to save.
fn token_result(token_set: TokenSet) -> Result<ffi::FfiTokenResult, String> {
    let Some(refresh_token) = token_set.refresh_token else {
        return Err("Server did not issue a refresh token".to_string());
    };
    Ok(ffi::FfiTokenResult {
        access_token: token_set.access_token,
        refresh_token,
    })
}

pub fn ffi_oauth_save_account(
    account: ffi::FfiNewOAuthAccount,
    refresh_token: String,
) -> Result<(), String> {
    let ffi::FfiNewOAuthAccount {
        jmap_url,
        username,
        email,
        label,
        issuer,
        client_id,
        resource,
        token_endpoint,
    } = account;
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
        history_sync: HistorySync::Off,
    };

    let mut multi =
        MultiAccountFileConfig::load()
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

pub async fn ffi_oauth_reauth_start(
    jmap_url: String,
    client_id: String,
    resource: String,
    redirect_uri: String,
) -> Result<ffi::FfiOAuthStartResult, String> {
    let metadata = discover_oauth_metadata(&jmap_url)
        .await
        .map_err(|e| e.to_string())?
        .metadata;

    let state: String = {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        std::time::SystemTime::now().hash(&mut hasher);
        format!("{:x}", hasher.finish())
    };

    let pkce_verifier = generate_code_verifier();
    let pkce_challenge = pkce_challenge_s256(&pkce_verifier);

    let auth_url = format!(
        "{}?response_type=code&client_id={}&redirect_uri={}&state={}&code_challenge={}&code_challenge_method=S256&scope={}&resource={}",
        metadata.authorization_endpoint,
        pct_encode(&client_id),
        pct_encode(&redirect_uri),
        pct_encode(&state),
        pct_encode(&pkce_challenge),
        pct_encode("urn:ietf:params:jmap:mail urn:ietf:params:jmap:submission"),
        pct_encode(&resource),
    );

    Ok(ffi::FfiOAuthStartResult {
        auth_url,
        state,
        client_id,
        token_endpoint: metadata.token_endpoint,
        issuer: metadata.issuer,
        resource,
        pkce_verifier,
    })
}

pub fn ffi_oauth_reauth_account(account_id: String, refresh_token: String) -> Result<(), String> {
    keyring::set_oauth_refresh(&account_id, &refresh_token)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token_set(refresh_token: Option<&str>) -> TokenSet {
        TokenSet {
            access_token: "access".into(),
            refresh_token: refresh_token.map(Into::into),
            expires_in: 3600,
            scope: "urn:ietf:params:jmap:mail".into(),
        }
    }

    #[test]
    fn token_result_passes_both_tokens_through() {
        let result = token_result(token_set(Some("refresh"))).unwrap();
        assert_eq!(result.access_token, "access");
        assert_eq!(result.refresh_token, "refresh");
    }

    #[test]
    fn token_result_without_refresh_token_is_an_error_not_a_panic() {
        let Err(e) = token_result(token_set(None)) else {
            panic!("expected an error when the server issues no refresh token");
        };
        assert_eq!(e, "Server did not issue a refresh token");
    }
}
