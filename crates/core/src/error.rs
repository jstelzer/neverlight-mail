//! Errors by kind, so callers decide what to do without reading text (#14).
//!
//! [`JmapError`] is an API call's failure, [`ConnectError`] a session's.
//! Both answer [`Recovery`]: what the caller should do about it. Frontends
//! that need `Clone` (iced messages, TUI results) carry a [`Failure`].

use std::time::Duration;

use neverlight_mail_oauth::OAuthError;
use serde_json::Value;

/// What the caller should do about a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recovery {
    /// The connection or session is unusable: transport failure after the
    /// client's own retries, or a 401/403 from the API. Reconnect, which
    /// refreshes an OAuth token; if that fails, its own error says why.
    Reconnect,
    /// The server asked us to wait (429/503 after retries, 5xx,
    /// `serverUnavailable`, `rateLimit`), or it couldn't be reached while
    /// connecting. Try again later.
    RetryLater,
    /// Only from connecting: the credential was rejected (`invalid_grant`,
    /// or 401/403 on the session resource with a fresh token).
    NeedsCredentials,
    /// Local state is stale: `cannotCalculateChanges`, `stateMismatch`.
    Resync,
    /// Retrying won't help; show it.
    Permanent,
}

/// A method-level error response (RFC 8620 §3.6.2, and per method).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MethodErrorKind {
    CannotCalculateChanges,
    StateMismatch,
    ServerUnavailable,
    ServerFail,
    ServerPartialFail,
    UnknownMethod,
    InvalidArguments,
    InvalidResultReference,
    Forbidden,
    AccountNotFound,
    AccountNotSupportedByMethod,
    AccountReadOnly,
    RequestTooLarge,
    AnchorNotFound,
    UnsupportedSort,
    UnsupportedFilter,
    TooManyChanges,
    /// Any other type, as the server sent it.
    Other(String),
}

impl MethodErrorKind {
    pub fn from_type(error_type: &str) -> Self {
        match error_type {
            "cannotCalculateChanges" => Self::CannotCalculateChanges,
            "stateMismatch" => Self::StateMismatch,
            "serverUnavailable" => Self::ServerUnavailable,
            "serverFail" => Self::ServerFail,
            "serverPartialFail" => Self::ServerPartialFail,
            "unknownMethod" => Self::UnknownMethod,
            "invalidArguments" => Self::InvalidArguments,
            "invalidResultReference" => Self::InvalidResultReference,
            "forbidden" => Self::Forbidden,
            "accountNotFound" => Self::AccountNotFound,
            "accountNotSupportedByMethod" => Self::AccountNotSupportedByMethod,
            "accountReadOnly" => Self::AccountReadOnly,
            "requestTooLarge" => Self::RequestTooLarge,
            "anchorNotFound" => Self::AnchorNotFound,
            "unsupportedSort" => Self::UnsupportedSort,
            "unsupportedFilter" => Self::UnsupportedFilter,
            "tooManyChanges" => Self::TooManyChanges,
            other => Self::Other(other.to_string()),
        }
    }
}

/// Why one object in a `/set` call wasn't created, updated or destroyed
/// (RFC 8620 §5.3, RFC 8621 §4.6, §5.3, §7.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetErrorKind {
    NotFound,
    Forbidden,
    OverQuota,
    TooLarge,
    RateLimit,
    InvalidPatch,
    WillDestroy,
    InvalidProperties,
    Singleton,
    StateMismatch,
    MailboxHasChild,
    MailboxHasEmail,
    BlobNotFound,
    TooManyKeywords,
    TooManyMailboxes,
    InvalidEmail,
    TooManyRecipients,
    NoRecipients,
    InvalidRecipients,
    ForbiddenMailFrom,
    ForbiddenFrom,
    ForbiddenToSend,
    /// Any other type, as the server sent it.
    Other(String),
}

impl SetErrorKind {
    pub fn from_type(error_type: &str) -> Self {
        match error_type {
            "notFound" => Self::NotFound,
            "forbidden" => Self::Forbidden,
            "overQuota" => Self::OverQuota,
            "tooLarge" => Self::TooLarge,
            "rateLimit" => Self::RateLimit,
            "invalidPatch" => Self::InvalidPatch,
            "willDestroy" => Self::WillDestroy,
            "invalidProperties" => Self::InvalidProperties,
            "singleton" => Self::Singleton,
            "stateMismatch" => Self::StateMismatch,
            "mailboxHasChild" => Self::MailboxHasChild,
            "mailboxHasEmail" => Self::MailboxHasEmail,
            "blobNotFound" => Self::BlobNotFound,
            "tooManyKeywords" => Self::TooManyKeywords,
            "tooManyMailboxes" => Self::TooManyMailboxes,
            "invalidEmail" => Self::InvalidEmail,
            "tooManyRecipients" => Self::TooManyRecipients,
            "noRecipients" => Self::NoRecipients,
            "invalidRecipients" => Self::InvalidRecipients,
            "forbiddenMailFrom" => Self::ForbiddenMailFrom,
            "forbiddenFrom" => Self::ForbiddenFrom,
            "forbiddenToSend" => Self::ForbiddenToSend,
            other => Self::Other(other.to_string()),
        }
    }
}

/// Errors from JMAP API calls.
#[derive(Debug, thiserror::Error)]
pub enum JmapError {
    #[error("Connection failed: {0}")]
    Transport(#[from] reqwest::Error),
    #[error("The server refused the request (HTTP {status})")]
    Unauthorized { status: u16 },
    #[error("HTTP {status} from the JMAP server")]
    Status {
        status: u16,
        retry_after: Option<Duration>,
    },
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{method} failed ({kind:?}): {description}")]
    Method {
        method: String,
        kind: MethodErrorKind,
        description: String,
    },
    #[error("{method} failed for {id} ({kind:?}){}", description.as_deref().map(|d| format!(": {d}")).unwrap_or_default())]
    SetFailed {
        method: String,
        id: String,
        kind: SetErrorKind,
        description: Option<String>,
    },
    /// A response that isn't what the request asks for.
    #[error("Unexpected JMAP response: {0}")]
    Protocol(String),
    #[error("Cache error: {0}")]
    Cache(#[from] crate::store::CacheError),
    /// Attachments over a size limit (#99), found before uploading or
    /// refused by the server.
    #[error("Can't send the attachments: {0}")]
    Attachments(#[from] crate::drafts::AttachmentRefusal),
    /// The mailbox's rights don't allow the change (#103); nothing was sent.
    #[error("{0}")]
    NotAllowed(#[from] crate::rights::NotAllowed),
}

impl JmapError {
    /// The error for a non-success HTTP status.
    pub(crate) fn from_status(status: reqwest::StatusCode, retry_after: Option<Duration>) -> Self {
        match status.as_u16() {
            status @ (401 | 403) => Self::Unauthorized { status },
            status => Self::Status {
                status,
                retry_after,
            },
        }
    }

    pub fn recovery(&self) -> Recovery {
        match self {
            Self::Transport(e) if e.is_decode() => Recovery::Permanent,
            Self::Transport(_) | Self::Unauthorized { .. } => Recovery::Reconnect,
            Self::Status { status, .. } => status_recovery(*status),
            Self::Method { kind, .. } => match kind {
                MethodErrorKind::CannotCalculateChanges | MethodErrorKind::StateMismatch => {
                    Recovery::Resync
                }
                MethodErrorKind::ServerUnavailable
                | MethodErrorKind::ServerFail
                | MethodErrorKind::ServerPartialFail => Recovery::RetryLater,
                MethodErrorKind::AccountNotFound => Recovery::Reconnect,
                _ => Recovery::Permanent,
            },
            Self::SetFailed { kind, .. } => match kind {
                SetErrorKind::RateLimit => Recovery::RetryLater,
                _ => Recovery::Permanent,
            },
            Self::Json(_)
            | Self::Protocol(_)
            | Self::Cache(_)
            | Self::Attachments(_)
            | Self::NotAllowed(_) => Recovery::Permanent,
        }
    }

    /// The server can't give changes since our state: resync from scratch.
    pub fn is_cannot_calculate_changes(&self) -> bool {
        matches!(
            self,
            Self::Method {
                kind: MethodErrorKind::CannotCalculateChanges,
                ..
            }
        )
    }
}

/// 429 and 5xx are worth retrying later; any other status isn't.
fn status_recovery(status: u16) -> Recovery {
    match status {
        429 | 500..=599 => Recovery::RetryLater,
        _ => Recovery::Permanent,
    }
}

/// Errors opening a JMAP session (RFC 8620 §2).
#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    #[error("Couldn't reach the JMAP server: {0}")]
    Transport(#[from] reqwest::Error),
    /// 401/403 on the session resource.
    #[error("The server rejected the credential (HTTP {status})")]
    Rejected { status: u16 },
    #[error("JMAP session HTTP {status}")]
    Status { status: u16 },
    /// The session object can't be used (malformed, no mail capability).
    #[error("{0}")]
    InvalidSession(String),
    #[error("OAuth token refresh failed: {0}")]
    Refresh(#[from] OAuthError),
}

impl ConnectError {
    pub(crate) fn from_status(status: reqwest::StatusCode) -> Self {
        match status.as_u16() {
            status @ (401 | 403) => Self::Rejected { status },
            status => Self::Status { status },
        }
    }

    pub fn recovery(&self) -> Recovery {
        match self {
            Self::Transport(_) => Recovery::RetryLater,
            Self::Rejected { .. } => Recovery::NeedsCredentials,
            Self::Status { status } => status_recovery(*status),
            Self::InvalidSession(_) => Recovery::Permanent,
            Self::Refresh(e) => match e {
                OAuthError::Http(_) => Recovery::RetryLater,
                // invalid_grant (revoked or expired), invalid_client (the
                // registration is gone): only a new sign-in fixes these.
                OAuthError::Token { status, .. } => match status {
                    429 | 500..=599 => Recovery::RetryLater,
                    _ => Recovery::NeedsCredentials,
                },
                _ => Recovery::Permanent,
            },
        }
    }
}

/// A failure as frontends carry it: what to do, and what to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub recovery: Recovery,
    pub message: String,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<JmapError> for Failure {
    fn from(e: JmapError) -> Self {
        Self {
            recovery: e.recovery(),
            message: e.to_string(),
        }
    }
}

impl From<ConnectError> for Failure {
    fn from(e: ConnectError) -> Self {
        Self {
            recovery: e.recovery(),
            message: e.to_string(),
        }
    }
}

/// The response to the method call `call_id`.
pub(crate) fn response<'a>(
    resp: &'a crate::client::JmapResponse,
    call_id: &str,
    method: &str,
) -> Result<&'a Value, JmapError> {
    resp.method_responses
        .iter()
        .find(|mc| mc.2 == call_id)
        .map(|mc| &mc.1)
        .ok_or_else(|| JmapError::Protocol(format!("Missing {method} response")))
}

/// The first object a `/set` response says wasn't created, updated or
/// destroyed, as an error.
pub(crate) fn check_set(set_response: &Value, method: &str) -> Result<(), JmapError> {
    let failed = ["notCreated", "notUpdated", "notDestroyed"]
        .into_iter()
        .filter_map(|key| set_response.get(key).and_then(Value::as_object))
        .find_map(|errors| errors.iter().next());
    let Some((id, err)) = failed else {
        return Ok(());
    };
    let field = |name: &str| err.get(name).and_then(Value::as_str);
    Err(JmapError::SetFailed {
        method: method.to_string(),
        id: id.clone(),
        kind: SetErrorKind::from_type(field("type").unwrap_or("unknown")),
        description: field("description").map(str::to_string),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn http_statuses_map_to_what_to_do() {
        let api = |code: u16| {
            let status = reqwest::StatusCode::from_u16(code).unwrap();
            JmapError::from_status(status, None).recovery()
        };
        assert_eq!(api(401), Recovery::Reconnect);
        assert_eq!(api(403), Recovery::Reconnect);
        assert_eq!(api(429), Recovery::RetryLater);
        assert_eq!(api(503), Recovery::RetryLater);
        assert_eq!(api(400), Recovery::Permanent);

        let session = |code: u16| {
            ConnectError::from_status(reqwest::StatusCode::from_u16(code).unwrap()).recovery()
        };
        assert_eq!(session(401), Recovery::NeedsCredentials);
        assert_eq!(session(403), Recovery::NeedsCredentials);
        assert_eq!(session(502), Recovery::RetryLater);
        assert_eq!(session(404), Recovery::Permanent);
    }

    #[test]
    fn method_errors_map_to_what_to_do() {
        let of = |t: &str| {
            JmapError::Method {
                method: "Email/changes".into(),
                kind: MethodErrorKind::from_type(t),
                description: String::new(),
            }
            .recovery()
        };
        assert_eq!(of("cannotCalculateChanges"), Recovery::Resync);
        assert_eq!(of("stateMismatch"), Recovery::Resync);
        assert_eq!(of("serverUnavailable"), Recovery::RetryLater);
        assert_eq!(of("invalidArguments"), Recovery::Permanent);
        assert_eq!(
            MethodErrorKind::from_type("somethingNew"),
            MethodErrorKind::Other("somethingNew".into())
        );
    }

    #[test]
    fn a_refused_grant_needs_a_new_sign_in_but_an_unreachable_endpoint_does_not() {
        let refused = |status: u16, error: Option<&str>| {
            ConnectError::Refresh(OAuthError::Token {
                status,
                error: error.map(str::to_string),
                description: None,
            })
            .recovery()
        };
        assert_eq!(
            refused(400, Some("invalid_grant")),
            Recovery::NeedsCredentials
        );
        assert_eq!(
            refused(401, Some("invalid_client")),
            Recovery::NeedsCredentials
        );
        assert_eq!(refused(503, None), Recovery::RetryLater);
        assert_eq!(refused(429, None), Recovery::RetryLater);
    }

    #[test]
    fn check_set_reports_the_first_failure_of_any_kind() {
        assert!(check_set(&json!({"updated": {"M1": null}}), "Email/set").is_ok());

        let err = check_set(
            &json!({"notUpdated": {"M1": {"type": "notFound"}}}),
            "Email/set",
        )
        .unwrap_err();
        assert!(matches!(
            err,
            JmapError::SetFailed { ref id, kind: SetErrorKind::NotFound, .. } if id == "M1"
        ));

        let err = check_set(
            &json!({"notCreated": {"draft": {"type": "overQuota", "description": "full"}}}),
            "Email/set",
        )
        .unwrap_err();
        assert!(matches!(
            err,
            JmapError::SetFailed { kind: SetErrorKind::OverQuota, description: Some(ref d), .. } if d == "full"
        ));

        let err = check_set(
            &json!({"notDestroyed": {"X": {"type": "mailboxHasEmail"}}}),
            "Mailbox/set",
        )
        .unwrap_err();
        assert!(matches!(
            err,
            JmapError::SetFailed {
                kind: SetErrorKind::MailboxHasEmail,
                ..
            }
        ));
    }

    #[test]
    fn a_concurrent_change_arrives_as_forbidden() {
        // Stalwart's refusal (#24): retried by intent later, not here.
        let err = check_set(
            &json!({"notUpdated": {"M1": {
                "type": "forbidden",
                "description": "Another process modified this message, please try again."
            }}}),
            "Email/set",
        )
        .unwrap_err();
        assert!(matches!(
            err,
            JmapError::SetFailed {
                kind: SetErrorKind::Forbidden,
                ..
            }
        ));
        assert_eq!(err.recovery(), Recovery::Permanent);
        assert_eq!(
            SetErrorKind::from_type("brandNew"),
            SetErrorKind::Other("brandNew".into())
        );
    }

    #[test]
    fn a_failure_keeps_the_recovery_and_the_text() {
        let failure = Failure::from(JmapError::Unauthorized { status: 401 });
        assert_eq!(failure.recovery, Recovery::Reconnect);
        assert_eq!(
            failure.to_string(),
            "The server refused the request (HTTP 401)"
        );
    }
}
