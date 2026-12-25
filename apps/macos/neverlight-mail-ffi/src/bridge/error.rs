//! Turning core errors into the bridge's `FfiError` (#14).

use neverlight_mail_core::config::ConfigNeedsInput;
use neverlight_mail_core::drafts::SendError;
use neverlight_mail_core::error::{ConnectError, Failure, JmapError, Recovery};
use neverlight_mail_core::search::SearchError;
use neverlight_mail_core::store::CacheError;

use super::ffi::FfiError;

/// For logs and tests; swift-bridge's derive covers only fieldless enums.
impl std::fmt::Debug for FfiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FfiError::NeedsSetup => f.write_str("NeedsSetup"),
            FfiError::TokenNeeded { account_id, .. } => write!(f, "TokenNeeded({account_id})"),
            FfiError::OAuthReauth { account_id } => write!(f, "OAuthReauth({account_id})"),
            FfiError::Reconnect { message } => write!(f, "Reconnect({message})"),
            FfiError::RetryLater { message } => write!(f, "RetryLater({message})"),
            FfiError::Resync { message } => write!(f, "Resync({message})"),
            FfiError::Failed { message } => write!(f, "Failed({message})"),
            FfiError::NeedsCredentials { message } => write!(f, "NeedsCredentials({message})"),
            FfiError::ConfirmMailbox { account_id, .. } => {
                write!(f, "ConfirmMailbox({account_id})")
            }
        }
    }
}

impl From<Failure> for FfiError {
    fn from(failure: Failure) -> Self {
        let message = failure.message;
        match failure.recovery {
            Recovery::Reconnect => FfiError::Reconnect { message },
            Recovery::RetryLater => FfiError::RetryLater { message },
            Recovery::Resync => FfiError::Resync { message },
            // Connect turns a rejected credential into TokenNeeded /
            // OAuthReauth, where the account is known.
            Recovery::NeedsCredentials => FfiError::NeedsCredentials { message },
            Recovery::Permanent => FfiError::Failed { message },
        }
    }
}

impl From<JmapError> for FfiError {
    fn from(e: JmapError) -> Self {
        Failure::from(e).into()
    }
}

impl From<ConnectError> for FfiError {
    fn from(e: ConnectError) -> Self {
        Failure::from(e).into()
    }
}

impl From<SendError> for FfiError {
    fn from(e: SendError) -> Self {
        Failure::from(e).into()
    }
}

impl From<CacheError> for FfiError {
    fn from(e: CacheError) -> Self {
        FfiError::Failed {
            message: e.to_string(),
        }
    }
}

/// A search that can't run as typed (#222).
impl From<SearchError> for FfiError {
    fn from(e: SearchError) -> Self {
        FfiError::Failed {
            message: e.to_string(),
        }
    }
}

/// A plain message: validation, config files, the keyring.
impl From<String> for FfiError {
    fn from(message: String) -> Self {
        FfiError::Failed { message }
    }
}

impl From<&str> for FfiError {
    fn from(message: &str) -> Self {
        message.to_string().into()
    }
}

impl From<neverlight_mail_oauth::OAuthError> for FfiError {
    fn from(e: neverlight_mail_oauth::OAuthError) -> Self {
        FfiError::Failed {
            message: e.to_string(),
        }
    }
}

impl From<ConfigNeedsInput> for FfiError {
    fn from(needs: ConfigNeedsInput) -> Self {
        match needs {
            ConfigNeedsInput::FullSetup => FfiError::NeedsSetup,
            ConfigNeedsInput::TokenOnly {
                account_id,
                username,
                jmap_url,
                ..
            } => FfiError::TokenNeeded {
                account_id,
                username,
                jmap_url,
            },
            ConfigNeedsInput::OAuthReauth { account_id, .. } => {
                FfiError::OAuthReauth { account_id }
            }
            ConfigNeedsInput::ConfirmMailbox(ask) => FfiError::ConfirmMailbox {
                confirmation_id: ask.confirmation_id(),
                question: ask.question(),
                account_id: ask.account_id,
            },
        }
    }
}

/// Run an async bridge call, a panic in it becoming `FfiError::Failed`
/// (#283). swift-bridge runs each call as a task and resumes Swift's await
/// from the task's end; a panic ends the task without that, and the Swift
/// caller waits forever, with nothing reported. Every `pub async fn` the
/// bridge declares runs its body through this (`just check-architecture`).
pub(crate) async fn guarded<T>(
    call: impl std::future::Future<Output = Result<T, FfiError>>,
) -> Result<T, FfiError> {
    match (CatchUnwind(Box::pin(call))).await {
        Ok(result) => result,
        Err(panic) => {
            let why = panic
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "no message".into());
            Err(FfiError::Failed {
                message: format!("Internal error (a bug in the app): {why}"),
            })
        }
    }
}

/// A future that ends with the panic of the one it wraps, if it panics.
struct CatchUnwind<F>(std::pin::Pin<Box<F>>);

impl<F: std::future::Future> std::future::Future for CatchUnwind<F> {
    type Output = std::thread::Result<F::Output>;

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        let inner = self.0.as_mut();
        // Not polled again after a panic: it's returned as the output.
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| inner.poll(cx))) {
            Ok(std::task::Poll::Pending) => std::task::Poll::Pending,
            Ok(std::task::Poll::Ready(output)) => std::task::Poll::Ready(Ok(output)),
            Err(panic) => std::task::Poll::Ready(Err(panic)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rejected_credential_names_the_account_to_prompt_for() {
        let needs = ConfigNeedsInput::OAuthReauth {
            account_id: "a1".into(),
            label: "Mail".into(),
            jmap_url: "https://mail.example/jmap/session".into(),
            username: String::new(),
            error: "refused".into(),
        };
        assert!(matches!(
            FfiError::from(needs),
            FfiError::OAuthReauth { ref account_id } if account_id == "a1"
        ));
        assert!(matches!(
            FfiError::from(ConfigNeedsInput::FullSetup),
            FfiError::NeedsSetup
        ));
    }

    #[test]
    fn api_failures_keep_what_to_do() {
        let e = FfiError::from(JmapError::Unauthorized { status: 401 });
        assert!(matches!(e, FfiError::Reconnect { .. }), "{e:?}");
        let e = FfiError::from(JmapError::Status {
            status: 503,
            retry_after: None,
        });
        assert!(matches!(e, FfiError::RetryLater { .. }), "{e:?}");
        // Without the account, a rejected credential can't name its prompt,
        // but it still says what it is (#17), never a plain failure.
        let e = FfiError::from(ConnectError::Rejected { status: 401 });
        assert!(matches!(e, FfiError::NeedsCredentials { .. }), "{e:?}");
        let e = FfiError::from(ConnectError::InvalidSession("no mail".into()));
        assert!(matches!(e, FfiError::Failed { .. }), "{e:?}");
    }
}
