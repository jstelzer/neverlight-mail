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
    /// A redirect to another origin, not followed (`http_client_builder`, #16).
    #[error("The server redirected the request to another site (HTTP {status}); not followed")]
    Redirected { status: u16 },
    #[error("HTTP {status} from the JMAP server")]
    Status {
        status: u16,
        retry_after: Option<Duration>,
    },
    /// JSON in a shape we don't understand: the server and the client
    /// disagree, which trying again won't fix.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    /// A body that isn't JSON at all: a proxy's or captive portal's page,
    /// or a response cut short. The body isn't kept (it may not be ours).
    #[error("The server's response wasn't JSON ({content_type}, {bytes} bytes)")]
    NotJson { content_type: String, bytes: usize },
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
    Cache(#[from] crate::engine::store::CacheError),
    /// Attachments over a size limit (#99), found before uploading or
    /// refused by the server.
    #[error("Can't send the attachments: {0}")]
    Attachments(#[from] crate::engine::drafts::AttachmentRefusal),
    /// The mailbox's rights don't allow the change (#103); nothing was sent.
    #[error("{0}")]
    NotAllowed(#[from] crate::engine::rights::NotAllowed),
    /// A folder can't be created, renamed or deleted as asked (#331).
    #[error("{0}")]
    Folder(#[from] crate::engine::folders::FolderRefusal),
    /// The whole request was refused (RFC 8620 §3.6.1), by the server or,
    /// for a limit the client can see, before sending it (#98).
    #[error("{}", request_error_text(kind, detail))]
    Request {
        kind: RequestErrorKind,
        detail: String,
    },
}

/// Why a whole request was refused (RFC 8620 §3.6.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestErrorKind {
    UnknownCapability,
    NotJson,
    NotRequest,
    /// Over a limit, named as the Session object names it
    /// (`maxSizeRequest`, `maxCallsInRequest`, `maxConcurrentRequests`).
    Limit(String),
    /// Any other type, as the server sent it.
    Other(String),
}

impl RequestErrorKind {
    /// From a `problem+json` body's `type` and, for `limit`, its `limit`.
    pub(crate) fn from_problem(problem: &Value) -> Self {
        let field = |name: &str| problem.get(name).and_then(Value::as_str).unwrap_or("");
        let kind = field("type");
        match kind.strip_prefix("urn:ietf:params:jmap:error:") {
            Some("unknownCapability") => Self::UnknownCapability,
            Some("notJSON") => Self::NotJson,
            Some("notRequest") => Self::NotRequest,
            Some("limit") => Self::Limit(field("limit").to_owned()),
            _ => Self::Other(kind.to_owned()),
        }
    }
}

fn request_error_text(kind: &RequestErrorKind, detail: &str) -> String {
    let what = match kind {
        RequestErrorKind::Limit(limit) => format!("The request is over the server's {limit}"),
        RequestErrorKind::UnknownCapability => {
            "The server doesn't support a capability the request uses".into()
        }
        RequestErrorKind::NotJson | RequestErrorKind::NotRequest => {
            "The server couldn't read the request".into()
        }
        RequestErrorKind::Other(kind) => format!("The server refused the request ({kind})"),
    };
    if detail.is_empty() {
        what
    } else {
        format!("{what}: {detail}")
    }
}

impl JmapError {
    /// The error for a failed API response: the request-level error its
    /// `problem+json` body names (RFC 8620 §3.6.1), else the status.
    pub(crate) fn from_failed_call(
        status: reqwest::StatusCode,
        retry_after: Option<Duration>,
        body: &[u8],
    ) -> Self {
        let problem = serde_json::from_slice::<Value>(body)
            .ok()
            .filter(|p| p.get("type").and_then(Value::as_str).is_some());
        let Some(problem) = problem else {
            return Self::from_status(status, retry_after);
        };
        let detail = problem
            .get("detail")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        Self::Request {
            kind: RequestErrorKind::from_problem(&problem),
            detail,
        }
    }

    /// A request over a limit the client can see, refused before sending.
    pub(crate) fn over_limit(limit: &str, detail: String) -> Self {
        Self::Request {
            kind: RequestErrorKind::Limit(limit.to_owned()),
            detail,
        }
    }

    /// Too many requests in flight: worth retrying after a moment.
    pub(crate) fn is_concurrency_limit(&self) -> bool {
        matches!(
            self,
            Self::Request { kind: RequestErrorKind::Limit(limit), .. }
                if limit == "maxConcurrentRequests"
        )
    }

    /// The error for a non-success HTTP status.
    pub(crate) fn from_status(status: reqwest::StatusCode, retry_after: Option<Duration>) -> Self {
        match status.as_u16() {
            status @ (401 | 403) => Self::Unauthorized { status },
            status @ 300..=399 => Self::Redirected { status },
            status => Self::Status {
                status,
                retry_after,
            },
        }
    }

    pub fn recovery(&self) -> Recovery {
        match self {
            Self::Transport(e) if e.is_decode() => Recovery::Permanent,
            // Reconnecting fetches the session again: a server that moved
            // names its new URLs there.
            Self::Transport(_) | Self::Unauthorized { .. } | Self::Redirected { .. } => {
                Recovery::Reconnect
            }
            Self::Status { status, .. } => status_recovery(*status),
            Self::NotJson { .. } => Recovery::RetryLater,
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
            | Self::NotAllowed(_)
            | Self::Folder(_) => Recovery::Permanent,
            // Too many in flight: the next try may fit.
            Self::Request {
                kind: RequestErrorKind::Limit(limit),
                ..
            } if limit == "maxConcurrentRequests" => Recovery::RetryLater,
            Self::Request { .. } => Recovery::Permanent,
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
    /// The session URL redirected to another origin, not followed
    /// (`http_client_builder`, #16): the token would be dropped there, and the
    /// session it answered with couldn't be trusted.
    #[error(
        "The server sent the sign-in to another site ({to}) and it wasn't followed; \
         if that's your mail server, use its address instead"
    )]
    Redirected { to: String },
    #[error("OAuth token refresh failed: {0}")]
    Refresh(#[from] OAuthError),
    /// No refresh token is stored: the server refused the last one and it
    /// was discarded (-08 §6.5), or it was never saved.
    #[error("The account is signed out; sign in again")]
    SignedOut,
    /// Another mailbox answered; nothing of this account's may go there.
    #[error(transparent)]
    OtherMailbox(#[from] crate::engine::account_identity::OtherMailbox),
    #[error("Couldn't check whose mail this is: {0}")]
    Unchecked(String),
    /// The refresh token couldn't be read, or a new one couldn't be stored,
    /// so the access token that came with it isn't used (-08 §6.4).
    #[error("Couldn't read or store the OAuth refresh token: {0}")]
    TokenStore(String),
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
            // Most often a captive portal, which passes.
            Self::Redirected { .. } => Recovery::RetryLater,
            Self::Refresh(e) => match e {
                // A redirect isn't followed (the refresh token would go
                // with it); most often a captive portal, which passes.
                OAuthError::Http(_) | OAuthError::Redirected { .. } => Recovery::RetryLater,
                // invalid_grant (revoked or expired), invalid_client (the
                // registration is gone): only a new sign-in fixes these.
                OAuthError::Token { status, .. } => match status {
                    429 | 500..=599 => Recovery::RetryLater,
                    _ => Recovery::NeedsCredentials,
                },
                _ => Recovery::Permanent,
            },
            Self::SignedOut | Self::OtherMailbox(_) => Recovery::NeedsCredentials,
            // A locked keychain, a full disk: worth trying again.
            Self::TokenStore(_) | Self::Unchecked(_) => Recovery::RetryLater,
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
    resp: &'a crate::engine::client::JmapResponse,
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
#[path = "error_tests.rs"]
mod tests;
