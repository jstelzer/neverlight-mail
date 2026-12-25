//! Why a connect failed.

use neverlight_mail_oauth::OAuthError;

use super::{Recovery, status_recovery};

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
    /// Nothing says whether it's the account's mailbox: the user must.
    #[error("{}", .0.question())]
    Unconfirmed(Box<crate::engine::account_identity::Unconfirmed>),
    #[error("The account was removed")]
    Removed,
    #[error("Couldn't check whose mail this is: {0}")]
    Unchecked(String),
    /// The refresh token couldn't be read, or a new one couldn't be stored,
    /// so the access token that came with it isn't used (-08 §6.4).
    #[error("Couldn't read or store the OAuth refresh token: {0}")]
    TokenStore(String),
}

impl From<crate::engine::account_identity::Unconfirmed> for ConnectError {
    fn from(ask: crate::engine::account_identity::Unconfirmed) -> Self {
        Self::Unconfirmed(Box::new(ask))
    }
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
            Self::Removed => Recovery::Permanent,
            Self::SignedOut | Self::OtherMailbox(_) | Self::Unconfirmed(_) => {
                Recovery::NeedsCredentials
            }
            // A locked keychain, a full disk: worth trying again.
            Self::TokenStore(_) | Self::Unchecked(_) => Recovery::RetryLater,
        }
    }
}
