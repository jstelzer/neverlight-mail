//! Authorization code exchange and token refresh (RFC 6749).

use crate::types::{OAuthError, TokenSet};

/// Exchange an authorization code for tokens.
///
/// `resource` is the one the code was authorized for (RFC 8707 §2.2), as
/// discovery found it.
pub async fn exchange_code(
    token_endpoint: &str,
    client_id: &str,
    code: &str,
    redirect_uri: &str,
    code_verifier: &str,
    resource: &str,
) -> Result<TokenSet, OAuthError> {
    let params = [
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("client_id", client_id),
        ("code_verifier", code_verifier),
        ("resource", resource),
    ];

    send_token_request(token_endpoint, &params).await
}

/// Refresh an access token using a refresh token.
///
/// `scope` is the OAuth scope to request (e.g. `"urn:ietf:params:oauth:scope:mail"`).
/// `resource` must match the resource used during the original authorization
/// (RFC 8707 — required by servers that use resource indicators).
pub async fn refresh_access_token(
    token_endpoint: &str,
    client_id: &str,
    refresh_token: &str,
    scope: &str,
    resource: &str,
) -> Result<TokenSet, OAuthError> {
    let params = [
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("client_id", client_id),
        ("scope", scope),
        ("resource", resource),
    ];

    send_token_request(token_endpoint, &params).await
}

async fn send_token_request(
    token_endpoint: &str,
    params: &[(&str, &str)],
) -> Result<TokenSet, OAuthError> {
    // No redirects at all, not even within the origin: the body is a code
    // and verifier, or a refresh token. As the mailmaint draft requires for
    // metadata (-08 §3.1), a redirect is an error (see http.rs).
    let http = crate::http_client_builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(30))
        .build()?;

    let resp = http.post(token_endpoint).form(params).send().await?;

    if resp.status().is_redirection() {
        return Err(OAuthError::Redirected {
            to: crate::redirect_target(&resp),
        });
    }
    if !resp.status().is_success() {
        let status = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        return Err(token_error(status, &body));
    }

    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| OAuthError::Exchange(format!("Failed to parse token response: {e}")))?;

    let access_token = body
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| OAuthError::Exchange("Missing access_token".into()))?
        .to_string();

    let refresh_token = body
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let expires_in = body
        .get("expires_in")
        .and_then(|v| v.as_u64())
        .unwrap_or(3600);

    let scope = body
        .get("scope")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    Ok(TokenSet {
        access_token,
        refresh_token,
        expires_in,
        scope,
    })
}

/// The token endpoint's refusal, with the RFC 6749 §5.2 `error` code when
/// the body carries one (it need not be JSON, e.g. a proxy's 502 page).
fn token_error(status: u16, body: &str) -> OAuthError {
    let json: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let field = |name: &str| json.get(name).and_then(|v| v.as_str()).map(str::to_string);
    OAuthError::Token {
        status,
        error: field("error"),
        description: field("error_description"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_grant_keeps_its_error_code() {
        let body = r#"{"error":"invalid_grant","error_description":"Refresh token revoked"}"#;
        let OAuthError::Token {
            status,
            error,
            description,
        } = token_error(400, body)
        else {
            panic!("not a token error");
        };
        assert_eq!(status, 400);
        assert_eq!(error.as_deref(), Some("invalid_grant"));
        assert_eq!(description.as_deref(), Some("Refresh token revoked"));
    }

    #[test]
    fn a_body_that_is_not_json_still_gives_the_status() {
        let OAuthError::Token { status, error, .. } = token_error(502, "<html>Bad Gateway</html>")
        else {
            panic!("not a token error");
        };
        assert_eq!((status, error), (502, None));
    }
}
