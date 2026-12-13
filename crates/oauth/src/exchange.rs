//! Authorization code exchange and token refresh (RFC 6749).

use crate::types::{OAuthError, ScopeRequest, TokenSet};

/// Exchange an authorization code for tokens.
///
/// `resource` is the one the code was authorized for (RFC 8707 §2.2), as
/// discovery found it. The tokens must grant `scope.required` (-08 §6.2:
/// the client checks); its optional scopes are kept if granted. The answer
/// must carry a refresh token (§6.2).
pub async fn exchange_code(
    token_endpoint: &str,
    client_id: &str,
    code: &str,
    redirect_uri: &str,
    code_verifier: &str,
    resource: &str,
    scope: ScopeRequest<'_>,
) -> Result<TokenSet, OAuthError> {
    let params = [
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("client_id", client_id),
        ("code_verifier", code_verifier),
        ("resource", resource),
    ];

    let tokens = send_token_request(token_endpoint, &params, scope).await?;
    if tokens.refresh_token.is_none() {
        return Err(OAuthError::Exchange(
            "The server issued no refresh token".into(),
        ));
    }
    Ok(tokens)
}

/// Refresh an access token using a refresh token.
///
/// `scope` is what to ask for: `required` the new access token must grant;
/// `optional` is what the sign-in was granted beyond it (#176), so a renewal
/// doesn't narrow the grant.
/// `resource` must match the resource used during the original authorization
/// (RFC 8707 — required by servers that use resource indicators).
pub async fn refresh_access_token(
    token_endpoint: &str,
    client_id: &str,
    refresh_token: &str,
    scope: ScopeRequest<'_>,
    resource: &str,
) -> Result<TokenSet, OAuthError> {
    let asked = scope.asked();
    let params = [
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("client_id", client_id),
        ("scope", asked.as_str()),
        ("resource", resource),
    ];

    send_token_request(token_endpoint, &params, scope).await
}

/// POST a token request and read the answer (-08 §6.2). The token must be a
/// bearer token (this crate doesn't do DPoP), and must grant every scope in
/// `scope.required`. A response without `scope` grants what was asked
/// (RFC 6749 §5.1).
async fn send_token_request(
    token_endpoint: &str,
    params: &[(&str, &str)],
    scope: ScopeRequest<'_>,
) -> Result<TokenSet, OAuthError> {
    let required = scope.required;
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

    // Case-insensitive (RFC 6749 §5.1): servers often send "bearer".
    let token_type = body
        .get("token_type")
        .and_then(|v| v.as_str())
        .unwrap_or("none");
    if !token_type.eq_ignore_ascii_case("bearer") {
        return Err(OAuthError::Exchange(format!(
            "The token is of type {token_type}, not Bearer"
        )));
    }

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
        .map_or_else(|| scope.asked(), str::to_string);
    if let Some(missing) = required
        .split_whitespace()
        .find(|r| !scope.split_whitespace().any(|g| g == *r))
    {
        return Err(OAuthError::Exchange(format!(
            "The server granted \"{scope}\", without {missing}"
        )));
    }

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

    use crate::test_server::{TestServer, json};

    const MAIL: &str = "urn:ietf:params:oauth:scope:mail";

    async fn exchange(response: &str) -> Result<TokenSet, OAuthError> {
        let server = TestServer::start(vec![json(response)]).await;
        let endpoint = format!("{}/token", server.base);
        exchange_code(
            &endpoint,
            "c",
            "code",
            "uri",
            "verifier",
            "res",
            ScopeRequest::required(MAIL),
        )
        .await
    }

    #[tokio::test]
    async fn the_token_type_is_compared_without_case() {
        let tokens = exchange(r#"{"access_token":"a","token_type":"bearer","refresh_token":"r"}"#)
            .await
            .expect("bearer");
        assert_eq!(tokens.scope, MAIL, "no scope in the answer: as asked");
    }

    #[tokio::test]
    async fn a_token_that_isnt_bearer_is_refused() {
        for body in [
            r#"{"access_token":"a","token_type":"DPoP","refresh_token":"r"}"#,
            r#"{"access_token":"a","refresh_token":"r"}"#,
        ] {
            let err = exchange(body).await.expect_err(body).to_string();
            assert!(err.contains("not Bearer"), "{err}");
        }
    }

    #[tokio::test]
    async fn a_grant_without_the_scope_asked_for_is_refused() {
        let body =
            r#"{"access_token":"a","token_type":"Bearer","refresh_token":"r","scope":"openid"}"#;
        let err = exchange(body).await.expect_err("no mail").to_string();
        assert!(err.contains(&format!("without {MAIL}")), "{err}");
    }

    #[tokio::test]
    async fn a_code_exchange_without_a_refresh_token_is_refused() {
        let err = exchange(r#"{"access_token":"a","token_type":"Bearer"}"#)
            .await
            .expect_err("no refresh token")
            .to_string();
        assert!(err.contains("no refresh token"), "{err}");
    }

    #[tokio::test]
    async fn a_refresh_may_keep_the_refresh_token() {
        let server = TestServer::start(vec![json(
            r#"{"access_token":"a","token_type":"Bearer","scope":"urn:ietf:params:oauth:scope:mail offline_access"}"#,
        )])
        .await;
        let endpoint = format!("{}/token", server.base);
        let tokens = refresh_access_token(&endpoint, "c", "r", ScopeRequest::required(MAIL), "res")
            .await
            .expect("refreshed");
        assert_eq!(tokens.refresh_token, None);
    }
}
