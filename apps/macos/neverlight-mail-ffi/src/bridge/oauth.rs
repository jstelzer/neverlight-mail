use super::error::guarded;
use neverlight_mail_core::session::{OAUTH_SCOPE, SIGN_IN_SCOPES};
use neverlight_mail_core::setup::{OAuthGrant, save_reauth};
use neverlight_mail_oauth::{
    AppInfo, ExpectedRedirect, IssuerParameter, OAuthFlow, Redirect, ScopeRequest, TokenSet,
    accept_redirect, exchange_code,
};

use super::ffi;
use super::ffi::FfiError;

pub async fn ffi_oauth_start(
    jmap_url: String,
    redirect_uri: String,
) -> Result<ffi::FfiOAuthStartResult, FfiError> {
    guarded(async move {
        let app_info = AppInfo {
            client_name: "Neverlight Mail".to_string(),
            client_uri: "https://neverlight.com".to_string(),
            software_id: "neverlight-mail".to_string(),
            software_version: env!("CARGO_PKG_VERSION").to_string(),
            redirect_uri: redirect_uri.clone(),
        };
        let flow = OAuthFlow::discover_and_register(&jmap_url, &app_info, SIGN_IN_SCOPES).await?;

        let auth_url = flow.authorization_url();

        Ok(ffi::FfiOAuthStartResult {
            auth_url,
            state: flow.state().to_string(),
            client_id: flow.client_id().to_string(),
            token_endpoint: flow.token_endpoint().to_string(),
            issuer: flow.issuer().to_string(),
            issuer_parameter: flow.issuer_parameter().into(),
            resource: flow.resource().to_string(),
            pkce_verifier: flow.pkce_verifier().to_string(),
            optional_scope: flow.optional_scope(),
        })
    })
    .await
}

/// Finish a sign-in from the URL the sign-in page sent the system back to:
/// check it (`state`, `iss`, the server's error; the same checks as the
/// desktop flow) and exchange its code, with the resource (RFC 8707).
pub async fn ffi_oauth_complete(
    response: ffi::FfiOAuthCallback,
) -> Result<ffi::FfiTokenResult, FfiError> {
    guarded(async move {
        let ffi::FfiOAuthCallback {
            callback_url,
            redirect_uri,
            state,
            issuer,
            issuer_parameter,
            token_endpoint,
            client_id,
            resource,
            pkce_verifier,
            optional_scope,
        } = response;
        let Some(redirect) = Redirect::from_url(&callback_url) else {
            return Err("The sign-in page came back without a code or an error".into());
        };
        let expected = ExpectedRedirect {
            state: &state,
            issuer: &issuer,
            issuer_parameter: issuer_parameter.into(),
        };
        let code = accept_redirect(&redirect, &expected)?;
        let token_set = exchange_code(
            &token_endpoint,
            &client_id,
            &code,
            &redirect_uri,
            &pkce_verifier,
            &resource,
            ScopeRequest {
                required: OAUTH_SCOPE,
                optional: &optional_scope,
            },
        )
        .await?;

        token_result(token_set)
    })
    .await
}

impl From<IssuerParameter> for ffi::FfiIssuerParameter {
    fn from(p: IssuerParameter) -> Self {
        match p {
            IssuerParameter::Sent => Self::Sent,
            IssuerParameter::NotAdvertised => Self::NotAdvertised,
        }
    }
}

impl From<ffi::FfiIssuerParameter> for IssuerParameter {
    fn from(p: ffi::FfiIssuerParameter) -> Self {
        match p {
            ffi::FfiIssuerParameter::Sent => Self::Sent,
            ffi::FfiIssuerParameter::NotAdvertised => Self::NotAdvertised,
        }
    }
}

/// Convert an exchanged token set for Swift. Must not panic: a panic would
/// unwind across the FFI boundary and abort the app. Without a refresh token
/// the account can't reconnect, so it's an error, not something to save.
fn token_result(token_set: TokenSet) -> Result<ffi::FfiTokenResult, FfiError> {
    let Some(refresh_token) = token_set.refresh_token else {
        return Err("Server did not issue a refresh token".into());
    };
    Ok(ffi::FfiTokenResult {
        access_token: token_set.access_token,
        refresh_token,
        scope: token_set.scope,
    })
}

/// Save a browser re-authorization. It starts like a new sign-in
/// (`ffi_oauth_start`): the old client id isn't reused, since -08 §4.5 has
/// the client register again whenever it signs in again. So the account
/// keeps everything but its grant, which is replaced whole.
pub fn ffi_oauth_reauth_account(
    account_id: String,
    start: ffi::FfiOAuthStartResult,
    tokens: ffi::FfiTokenResult,
) -> Result<(), FfiError> {
    let grant = OAuthGrant {
        issuer: start.issuer,
        client_id: start.client_id,
        resource: start.resource,
        token_endpoint: start.token_endpoint,
        access_token: tokens.access_token,
        refresh_token: tokens.refresh_token,
        scope: tokens.scope,
    };
    save_reauth(&account_id, grant).map_err(FfiError::from)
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
        assert!(
            matches!(e, FfiError::Failed { ref message } if message == "Server did not issue a refresh token"),
            "{e:?}"
        );
    }
}
