//! JMAP Session management (RFC 8620 §2).
//!
//! Handles `.well-known/jmap` discovery, capability negotiation,
//! and construction of `JmapClient` from session data.

use crate::engine::account_identity::ServerIdentity;
use crate::engine::client::{JmapClient, Renewal};
use crate::engine::config::AccountConfig;
use crate::engine::error::ConnectError;
use crate::engine::vacation::CAP_VACATION;

/// The OAuth scope for mail access (draft-ietf-mailmaint-oauth-public), used
/// when signing in and when refreshing. `urn:ietf:params:jmap:*` strings are
/// JMAP capability names, not scopes: Fastmail tolerates them, Stalwart
/// lists only this one.
pub const OAUTH_SCOPE: &str = "urn:ietf:params:oauth:scope:mail";

/// Parsed JMAP Session object (RFC 8620 §2).
#[derive(Debug, Clone)]
pub struct JmapSession {
    /// Who the server says the signed-in user is (RFC 8620 §2 `username`).
    pub username: String,
    pub api_url: String,
    pub upload_url: String,
    pub download_url: String,
    pub event_source_url: Option<String>,
    pub account_id: String,
    pub state: String,
    pub max_objects_in_get: u32,
    pub max_objects_in_set: u32,
    pub max_calls_in_request: u32,
    /// The largest API request body, in bytes (`maxSizeRequest`). `None` if
    /// the server doesn't say.
    pub max_size_request: Option<u64>,
    /// How many API requests may be in flight at once
    /// (`maxConcurrentRequests`). `None` if the server doesn't say.
    pub max_concurrent_requests: Option<u32>,
    /// How many uploads may be in flight at once (`maxConcurrentUpload`).
    pub max_concurrent_upload: Option<u32>,
    /// The largest blob the upload endpoint takes, in bytes (`maxSizeUpload`,
    /// RFC 8620 §2). `None` if the server doesn't say.
    pub max_size_upload: Option<u64>,
    /// The most attachment bytes one email may carry, for the mail account
    /// (`maxSizeAttachmentsPerEmail`, RFC 8621 §1.3.1). `None` if unsaid.
    pub max_size_attachments_per_email: Option<u64>,
    /// Server advertises push (WebSocket or EventSource).
    pub supports_push: bool,
    /// Server advertises `urn:ietf:params:jmap:submission`.
    pub supports_submission: bool,
    /// The account holding the vacation response (RFC 8621 §8), if the
    /// server offers one (`vacation_account`).
    pub vacation_account: Option<String>,
}

impl JmapSession {
    /// Connect to a JMAP server using an AccountConfig.
    ///
    /// For app passwords, auto-detects Bearer vs Basic from token prefix.
    /// For OAuth, uses the access token as Bearer (caller must refresh first).
    ///
    /// Auto-heals stale capability flags in the on-disk config when the
    /// server's advertised capabilities differ from what was saved.
    pub async fn connect(config: &AccountConfig) -> Result<(Self, JmapClient), ConnectError> {
        use crate::engine::config::AuthMethod;
        let result = match &config.auth {
            AuthMethod::AppPassword { token } => {
                Self::connect_with_app_password(&config.jmap_url, &config.username, token).await
            }
            AuthMethod::OAuth {
                access_token,
                token_endpoint,
                client_id,
                resource,
                ..
            } => {
                // If we have a cached access token, try it first
                if let Some(token) = access_token.as_deref() {
                    match Self::connect_with_token(&config.jmap_url, token).await {
                        Ok(result) => return Self::maybe_heal_capabilities(config, result),
                        Err(e) => {
                            log::info!("Cached OAuth access token failed ({}), refreshing", e);
                        }
                    }
                }

                // -08 §6.4, §6.5: one at a time, the stored token, the new
                // one stored before the access token is used.
                let grant = crate::engine::oauth_refresh::Grant {
                    account_id: &config.id,
                    token_endpoint,
                    client_id,
                    resource,
                };
                let store = &*crate::engine::secrets::REFRESH_TOKENS;
                let fresh = crate::engine::oauth_refresh::refresh(&grant, store).await?;

                // Renewed before it expires, while the account is in use
                // (-08 §6.3; `client/renewal.rs`).
                let renewal = Renewal::after(&grant, store, fresh.expires_in);
                Self::connect_with_token(&config.jmap_url, &fresh.access_token)
                    .await
                    .map(|(session, client)| (session, client.with_renewal(renewal)))
            }
        };

        match result {
            Ok(pair) => Self::maybe_heal_capabilities(config, pair),
            Err(e) => Err(e),
        }
    }

    /// Compare discovered capabilities against config; update the file if
    /// stale. Also records who the server says the account is (#26).
    fn maybe_heal_capabilities(
        config: &AccountConfig,
        pair: (Self, JmapClient),
    ) -> Result<(Self, JmapClient), ConnectError> {
        let (ref session, _) = pair;
        crate::engine::account_identity::record(&config.id, &ServerIdentity::of(session));
        let stale_push = config.capabilities.supports_push != session.supports_push;
        let stale_submission =
            config.capabilities.supports_submission != session.supports_submission;

        if stale_push || stale_submission {
            log::info!(
                "Healing capabilities for account {}: push {}→{}, submission {}→{}",
                config.id,
                config.capabilities.supports_push,
                session.supports_push,
                config.capabilities.supports_submission,
                session.supports_submission,
            );
            if let Ok(Some(mut multi)) = crate::engine::config::MultiAccountFileConfig::load()
                && let Some(fac) = multi.accounts.iter_mut().find(|a| a.id == config.id)
            {
                fac.capabilities.supports_push = session.supports_push;
                fac.capabilities.supports_submission = session.supports_submission;
                if let Err(e) = multi.save() {
                    log::warn!("Failed to save healed capabilities: {e}");
                }
            }
        }

        Ok(pair)
    }

    /// Connect with an API token or app password: a Fastmail API token
    /// (`fmu1-`) as Bearer, anything else as Basic with the username.
    pub async fn connect_with_app_password(
        session_url: &str,
        username: &str,
        token: &str,
    ) -> Result<(Self, JmapClient), ConnectError> {
        let (session, client) = if token.starts_with("fmu1-") {
            Self::connect_with_token(session_url, token).await?
        } else {
            Self::connect_with_basic(session_url, username, token).await?
        };
        Ok((session, client.with_login(username)))
    }

    /// Connect using a bearer token (e.g. Fastmail API token with `fmu1-` prefix).
    pub async fn connect_with_token(
        session_url: &str,
        token: &str,
    ) -> Result<(Self, JmapClient), ConnectError> {
        let auth = format!("Bearer {token}");
        Self::connect_with_auth(session_url, &auth).await
    }

    /// Connect using basic auth (e.g. Fastmail app password with `mu1-` prefix).
    pub async fn connect_with_basic(
        session_url: &str,
        username: &str,
        password: &str,
    ) -> Result<(Self, JmapClient), ConnectError> {
        let auth = basic_auth(username, password);
        Self::connect_with_auth(session_url, &auth).await
    }

    async fn connect_with_auth(
        session_url: &str,
        auth: &str,
    ) -> Result<(Self, JmapClient), ConnectError> {
        // Redirects are followed within the origin only (#16,
        // http_client_builder): one that leaves it would drop the token, and
        // the session that site answered with would name where the token
        // goes next. It comes back as the 3xx.
        let http = neverlight_mail_oauth::http_client_builder().build()?;
        let resp = http
            .get(session_url)
            .header("Authorization", auth)
            .send()
            .await?;

        if resp.status().is_redirection() {
            return Err(ConnectError::Redirected {
                to: neverlight_mail_oauth::redirect_target(&resp),
            });
        }
        if !resp.status().is_success() {
            return Err(ConnectError::from_status(resp.status()));
        }

        let body: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| ConnectError::InvalidSession(format!("JMAP session parse error: {e}")))?;

        let session = Self::parse(&body).map_err(ConnectError::InvalidSession)?;
        session
            .check_endpoints(session_url)
            .map_err(ConnectError::InvalidSession)?;
        let client =
            JmapClient::new(session_url.to_owned(), &session, auth.to_owned()).map_err(|e| {
                ConnectError::InvalidSession(format!("Failed to build JMAP client: {e}"))
            })?;

        Ok((session, client))
    }

    /// The session names where the credential goes next (`apiUrl` and the
    /// rest): -08 §7.2 trusts those only if they're https and no template
    /// expression sits in their scheme or authority. A session fetched over
    /// https may not send the credential anywhere over plain http; one
    /// fetched over http (the local test servers) is held to the second
    /// rule only.
    pub(crate) fn check_endpoints(&self, session_url: &str) -> Result<(), String> {
        let https = session_url.starts_with("https://");
        let endpoints = [
            ("apiUrl", Some(&self.api_url)),
            ("uploadUrl", Some(&self.upload_url)),
            ("downloadUrl", Some(&self.download_url)),
            ("eventSourceUrl", self.event_source_url.as_ref()),
        ];
        for (name, url) in endpoints {
            let Some(url) = url.filter(|u| !u.is_empty()) else {
                continue;
            };
            let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
            let authority = rest.split('/').next().unwrap_or("");
            if scheme.contains('{') || authority.contains('{') {
                return Err(format!(
                    "The session's {name} ({url}) has a template in its scheme or host"
                ));
            }
            if https && scheme != "https" {
                return Err(format!(
                    "The session's {name} ({url}) isn't https; the credential won't be sent there"
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn parse(json: &serde_json::Value) -> Result<Self, String> {
        let capabilities = json
            .get("capabilities")
            .and_then(|v| v.as_object())
            .ok_or("Missing capabilities in session")?;

        if !has_mail_capability(capabilities) {
            return Err("Server does not support urn:ietf:params:jmap:mail".into());
        }

        let api_url = json
            .get("apiUrl")
            .and_then(|v| v.as_str())
            .ok_or("Missing apiUrl")?
            .to_string();

        let upload_url = json
            .get("uploadUrl")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let download_url = json
            .get("downloadUrl")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let event_source_url = json
            .get("eventSourceUrl")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        let (account_id, account) = mail_account(json)?;

        let state = json
            .get("state")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        // Extract core capability limits
        let core_caps = capabilities
            .get("urn:ietf:params:jmap:core")
            .and_then(|v| v.as_object());

        let max_objects_in_get = core_caps
            .and_then(|c| c.get("maxObjectsInGet"))
            .and_then(|v| v.as_u64())
            .unwrap_or(500) as u32;

        let max_objects_in_set = core_caps
            .and_then(|c| c.get("maxObjectsInSet"))
            .and_then(|v| v.as_u64())
            .unwrap_or(500) as u32;

        let max_calls_in_request = core_caps
            .and_then(|c| c.get("maxCallsInRequest"))
            .and_then(|v| v.as_u64())
            .unwrap_or(16) as u32;

        let core_limit = |name: &str| core_caps.and_then(|c| c.get(name)).and_then(|v| v.as_u64());
        let max_size_upload = core_limit("maxSizeUpload");
        let max_size_request = core_limit("maxSizeRequest");
        let max_concurrent_requests =
            core_limit("maxConcurrentRequests").map(|n| n.clamp(1, u32::MAX.into()) as u32);
        let max_concurrent_upload =
            core_limit("maxConcurrentUpload").map(|n| n.clamp(1, u32::MAX.into()) as u32);
        let max_size_attachments_per_email = account
            .pointer("/accountCapabilities/urn:ietf:params:jmap:mail/maxSizeAttachmentsPerEmail")
            .and_then(|v| v.as_u64());

        let (supports_push, supports_submission) = detect_capabilities(capabilities, json);
        let vacation_account = vacation_account(json, account_id);

        Ok(JmapSession {
            username: json["username"].as_str().unwrap_or_default().to_string(),
            api_url,
            upload_url,
            download_url,
            event_source_url,
            account_id: account_id.clone(),
            state,
            max_objects_in_get,
            max_objects_in_set,
            max_calls_in_request,
            max_size_request,
            max_concurrent_requests,
            max_concurrent_upload,
            max_size_upload,
            max_size_attachments_per_email,
            supports_push,
            supports_submission,
            vacation_account,
        })
    }
}

/// The account to use for mail: the one the session names as primary for
/// mail (`primaryAccounts`, RFC 8620 §2). A server that doesn't say, or
/// names an account it doesn't list, gets a guess: the first personal
/// account with the mail capability, then any with it, then any. Sessions
/// can list shared accounts and non-mail ones (Fastmail's contacts and
/// calendars, which refuse `Mailbox/get`).
fn mail_account(json: &serde_json::Value) -> Result<(&String, &serde_json::Value), String> {
    let accounts = json
        .get("accounts")
        .and_then(|v| v.as_object())
        .ok_or("Missing accounts in session")?;

    let primary = json
        .pointer("/primaryAccounts/urn:ietf:params:jmap:mail")
        .and_then(|v| v.as_str());
    if let Some(id) = primary {
        if let Some(found) = accounts.get_key_value(id) {
            return Ok(found);
        }
        log::warn!("The session's primary mail account {id} isn't in its accounts; guessing");
    }

    let has_mail_capability = |v: &serde_json::Value| -> bool {
        v.get("accountCapabilities")
            .and_then(|c| c.as_object())
            .is_some_and(|caps| caps.contains_key("urn:ietf:params:jmap:mail"))
    };
    accounts
        .iter()
        .find(|(_, v)| {
            has_mail_capability(v)
                && v.get("isPersonal")
                    .and_then(|p| p.as_bool())
                    .unwrap_or(false)
        })
        .or_else(|| accounts.iter().find(|(_, v)| has_mail_capability(v)))
        .or_else(|| accounts.iter().next())
        .ok_or_else(|| "No accounts in session".to_owned())
}

/// The account whose vacation response to use: the session's primary
/// account for the capability, else the mail account if it has it. `None`
/// when neither does (a server without it, or a session whose credential
/// doesn't reach it).
fn vacation_account(json: &serde_json::Value, mail_account: &str) -> Option<String> {
    let has_it = |id: &str| {
        json.get("accounts")
            .and_then(|a| a.get(id))
            .and_then(|a| a.get("accountCapabilities"))
            .and_then(|c| c.as_object())
            .is_some_and(|caps| caps.contains_key(CAP_VACATION))
    };
    json.get("primaryAccounts")
        .and_then(|p| p.get(CAP_VACATION))
        .and_then(|v| v.as_str())
        .into_iter()
        .chain([mail_account])
        .find(|id| has_it(id))
        .map(str::to_owned)
}

impl JmapSession {
    /// A session at `base` (`{base}/api`, `{base}/events`, …) with account
    /// `acct`, push, no submission and no size limits. For tests that run a
    /// local server.
    #[cfg(test)]
    pub(crate) fn for_test(base: &str) -> JmapSession {
        JmapSession {
            username: "alice".into(),
            api_url: format!("{base}/api"),
            upload_url: format!("{base}/upload"),
            download_url: format!("{base}/download/{{blobId}}"),
            event_source_url: Some(format!("{base}/events")),
            account_id: "acct".into(),
            state: "s1".into(),
            max_objects_in_get: 500,
            max_objects_in_set: 500,
            max_calls_in_request: 16,
            max_size_request: None,
            max_concurrent_requests: None,
            max_concurrent_upload: None,
            max_size_upload: None,
            max_size_attachments_per_email: None,
            supports_push: true,
            supports_submission: false,
            vacation_account: None,
        }
    }
}

/// Detect push and submission support from a JMAP session's capabilities object.
pub(crate) fn detect_capabilities(
    capabilities: &serde_json::Map<String, serde_json::Value>,
    session_json: &serde_json::Value,
) -> (bool, bool) {
    let supports_push = capabilities.contains_key("urn:ietf:params:jmap:websocket")
        || session_json
            .get("eventSourceUrl")
            .and_then(|v| v.as_str())
            .is_some();
    let supports_submission = capabilities.contains_key("urn:ietf:params:jmap:submission");
    (supports_push, supports_submission)
}

/// Check whether a capabilities object advertises JMAP Mail.
pub(crate) fn has_mail_capability(
    capabilities: &serde_json::Map<String, serde_json::Value>,
) -> bool {
    capabilities.contains_key("urn:ietf:params:jmap:mail")
}

fn basic_auth(username: &str, password: &str) -> String {
    use std::io::Write;
    let mut buf = Vec::new();
    write!(buf, "{}:{}", username, password).unwrap();
    format!("Basic {}", base64_encode(&buf))
}

fn base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::new();
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).map(|&b| b as u32).unwrap_or(0);
        let b2 = chunk.get(2).map(|&b| b as u32).unwrap_or(0);
        let triple = (b0 << 16) | (b1 << 8) | b2;
        result.push(ALPHABET[((triple >> 18) & 0x3F) as usize] as char);
        result.push(ALPHABET[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            result.push(ALPHABET[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            result.push('=');
        }
        if chunk.len() > 2 {
            result.push(ALPHABET[(triple & 0x3F) as usize] as char);
        } else {
            result.push('=');
        }
    }
    result
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
