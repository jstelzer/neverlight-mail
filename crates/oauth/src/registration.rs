//! Dynamic client registration (RFC 7591), as
//! draft-ietf-mailmaint-oauth-public-08 §4 profiles it.

use crate::profile::registered_redirect_uri;
use crate::types::{AppInfo, ClientRegistration, OAuthError, OAuthMetadata};

/// Register a public client with the authorization server.
///
/// `scope` is every scope to register, space-separated (e.g.
/// `"urn:ietf:params:oauth:scope:mail offline_access"`). A loopback redirect
/// URI is registered without its port (-08 §4.2). The response's
/// `redirect_uris` must still hold it (§4.4); its `scope` comes back in the
/// registration for the caller to check.
pub async fn register_client(
    metadata: &OAuthMetadata,
    app_info: &AppInfo,
    scope: &str,
) -> Result<ClientRegistration, OAuthError> {
    let redirect_uri = registered_redirect_uri(&app_info.redirect_uri);
    let payload = serde_json::json!({
        "redirect_uris": [&redirect_uri],
        "token_endpoint_auth_method": "none",
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "scope": scope,
        "client_name": &app_info.client_name,
        "client_uri": &app_info.client_uri,
        "software_id": &app_info.software_id,
        "software_version": &app_info.software_version,
    });

    // No redirects: a registration answered from elsewhere would hand the
    // client someone else's client_id (see http.rs).
    let http = crate::http_client_builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(15))
        .build()?;

    let resp = http
        .post(&metadata.registration_endpoint)
        .json(&payload)
        .send()
        .await?;

    if resp.status().is_redirection() {
        return Err(OAuthError::Redirected {
            to: crate::redirect_target(&resp),
        });
    }
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(OAuthError::Registration(format!("HTTP {status}: {body}")));
    }

    let body: serde_json::Value = resp.json().await.map_err(|e| {
        OAuthError::Registration(format!("Failed to parse registration response: {e}"))
    })?;

    let client_id = body
        .get("client_id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            OAuthError::Registration("Missing client_id in registration response".into())
        })?
        .to_string();

    if let Some(uris) = body.get("redirect_uris").and_then(|v| v.as_array())
        && !uris.iter().any(|u| u.as_str() == Some(&redirect_uri))
    {
        return Err(OAuthError::Registration(format!(
            "The server registered the client without the redirect URI {redirect_uri}"
        )));
    }
    let scope = body
        .get("scope")
        .and_then(|v| v.as_str())
        .map(str::to_owned);

    Ok(ClientRegistration { client_id, scope })
}
