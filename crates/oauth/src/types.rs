//! OAuth type definitions.

use serde::{Deserialize, Serialize};

/// OAuth authorization server metadata (RFC 8414).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthMetadata {
    pub issuer: String,
    pub registration_endpoint: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    #[serde(default)]
    pub scopes_supported: Vec<String>,
    #[serde(default)]
    pub response_types_supported: Vec<String>,
    #[serde(default)]
    pub grant_types_supported: Vec<String>,
    #[serde(default)]
    pub token_endpoint_auth_methods_supported: Vec<String>,
    #[serde(default)]
    pub code_challenge_methods_supported: Vec<String>,
    #[serde(default)]
    pub revocation_endpoint: Option<String>,
    /// RFC 9207: the server puts `iss` on its redirects.
    #[serde(default)]
    pub authorization_response_iss_parameter_supported: bool,
    /// The resource indicators this server's tokens may be used with
    /// (-08 §3.3.1). When present, the resource sent and every URL a token
    /// goes to must match an entry (§5.2, §7.1).
    #[serde(default)]
    pub protected_resources: Option<Vec<String>>,
}

/// What discovery found for a protected resource.
#[derive(Debug, Clone)]
pub struct Discovered {
    /// The resource's identifier, from its metadata (RFC 9728 `resource`).
    /// Sent as the `resource` parameter (RFC 8707) when authorizing and
    /// refreshing.
    pub resource: String,
    /// Its authorization server's metadata (RFC 8414).
    pub metadata: OAuthMetadata,
}

/// Result of dynamic client registration (RFC 7591).
#[derive(Debug, Clone)]
pub struct ClientRegistration {
    pub client_id: String,
    /// The scope the server registered, if its response says (-08 §4.4:
    /// it wins over the one asked for).
    pub scope: Option<String>,
}

/// The scopes a sign-in or a renewal asks for (#176): the consumer's
/// `required` scope, which the tokens must grant, and `optional` ones for
/// features, welcome if granted. Both space-separated; `optional` may be
/// empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScopeRequest<'a> {
    pub required: &'a str,
    pub optional: &'a str,
}

impl<'a> ScopeRequest<'a> {
    /// Only what's required.
    pub fn required(required: &'a str) -> Self {
        Self {
            required,
            optional: "",
        }
    }

    /// Every scope asked for, required first, each once.
    pub fn asked(&self) -> String {
        let mut all: Vec<&str> = Vec::new();
        for scope in self
            .required
            .split_whitespace()
            .chain(self.optional.split_whitespace())
        {
            if !all.contains(&scope) {
                all.push(scope);
            }
        }
        all.join(" ")
    }
}

/// Token set returned from authorization code exchange or refresh.
#[derive(Debug, Clone)]
pub struct TokenSet {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in: u64,
    /// What the server granted: the answer's `scope`, else what was asked
    /// (RFC 6749 §5.1). Store it to ask for the same on renewal (#176).
    pub scope: String,
}

/// Application identity for dynamic client registration.
pub struct AppInfo {
    pub client_name: String,
    pub client_uri: String,
    pub software_id: String,
    pub software_version: String,
    pub redirect_uri: String,
}

/// Errors from the OAuth flow.
#[derive(Debug, thiserror::Error)]
pub enum OAuthError {
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("Discovery failed: {0}")]
    Discovery(String),
    #[error("Registration failed: {0}")]
    Registration(String),
    /// The token endpoint answered successfully but not with usable tokens.
    #[error("Token exchange failed: {0}")]
    Exchange(String),
    /// The token endpoint refused the request (RFC 6749 §5.2). `error` is
    /// the code from the body, e.g. `invalid_grant` for a revoked or
    /// expired refresh token, when the body carries one.
    #[error(
        "Token request refused (HTTP {status}): {}{}",
        error.as_deref().unwrap_or("no error code"),
        description.as_deref().map(|d| format!(": {d}")).unwrap_or_default()
    )]
    Token {
        status: u16,
        error: Option<String>,
        description: Option<String>,
    },
    #[error("Redirect error: {0}")]
    Redirect(String),
    /// The token or registration endpoint answered with a redirect, which
    /// isn't followed (`http.rs`): the request carried a code and verifier,
    /// a refresh token, or asked for a client_id. `to` is the origin it
    /// pointed to. Often a captive portal.
    #[error("The OAuth server answered with a redirect (to {to}); not followed")]
    Redirected { to: String },
    /// The authorization server sent the browser back with an error
    /// (RFC 6749 §4.1.2.1), e.g. `access_denied` or `invalid_target`.
    #[error("Authorization failed: {error}: {description}")]
    Authorization { error: String, description: String },
    #[error("State mismatch: expected {expected}, got {actual}")]
    StateMismatch { expected: String, actual: String },
    /// The redirect's `iss` (RFC 9207) isn't the issuer this sign-in
    /// started with, or it's missing from a server that sends it.
    #[error("Issuer mismatch: expected {expected}, got {}", actual.as_deref().unwrap_or("no iss"))]
    IssuerMismatch {
        expected: String,
        actual: Option<String>,
    },
}
