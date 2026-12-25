//! What a failed connect asks of the user, if anything.

use crate::engine::account_identity::to_confirm;
use crate::engine::config::{AccountConfig, AuthMethod, ConfigNeedsInput};
use crate::engine::error::{Failure, Recovery};

/// What a failed connect needs from the user when the server rejected the
/// account's credential: browser sign-in again for an OAuth account, a new
/// token for the rest; or, when it's accepted but nothing says the mailbox is
/// this account's, whether it is. `None` for any other failure (network, server error),
/// which a retry may fix.
///
/// Decided by [`Recovery::NeedsCredentials`]: a refresh the token endpoint
/// refused (`invalid_grant`), or a 401/403 on the session resource.
pub fn needs_input_after_connect_error(
    account: &AccountConfig,
    failure: &Failure,
) -> Option<ConfigNeedsInput> {
    if failure.recovery != Recovery::NeedsCredentials {
        return None;
    }
    if let Some(ask) = to_confirm(&account.id) {
        return Some(ConfigNeedsInput::ConfirmMailbox(ask));
    }
    let error = &failure.message;
    Some(match account.auth {
        AuthMethod::OAuth { .. } => ConfigNeedsInput::OAuthReauth {
            account_id: account.id.clone(),
            label: account.label.clone(),
            jmap_url: account.jmap_url.clone(),
            username: account.username.clone(),
            error: error.to_string(),
        },
        AuthMethod::AppPassword { .. } => ConfigNeedsInput::TokenOnly {
            account_id: account.id.clone(),
            jmap_url: account.jmap_url.clone(),
            username: account.username.clone(),
            error: Some(error.to_string()),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::config::{AccountCapabilities, HistorySync};
    use crate::engine::error::ConnectError;
    use neverlight_mail_oauth::OAuthError;

    const URL: &str = "https://api.fastmail.com/jmap/session";

    fn resolved(auth: AuthMethod) -> AccountConfig {
        AccountConfig {
            id: "a".into(),
            label: "Mail".into(),
            jmap_url: URL.into(),
            username: "me".into(),
            auth,
            email_addresses: vec![],
            capabilities: AccountCapabilities::default(),
            history_sync: HistorySync::Off,
        }
    }

    fn resolved_oauth() -> AccountConfig {
        resolved(AuthMethod::OAuth {
            issuer: "https://auth.example".into(),
            client_id: "c".into(),
            token_endpoint: "https://auth.example/token".into(),
            refresh_token: "r".into(),
            access_token: None,
            resource: URL.into(),
            scope: None,
        })
    }

    fn failed(e: ConnectError) -> Failure {
        Failure::from(e)
    }

    #[test]
    fn session_401_asks_oauth_accounts_to_sign_in_again() {
        let rejected = failed(ConnectError::Rejected { status: 401 });
        let needs = needs_input_after_connect_error(&resolved_oauth(), &rejected);
        assert!(matches!(needs, Some(ConfigNeedsInput::OAuthReauth { .. })));
    }

    #[test]
    fn session_401_asks_token_accounts_for_a_new_token() {
        let account = resolved(AuthMethod::AppPassword { token: "t".into() });
        let needs = needs_input_after_connect_error(
            &account,
            &failed(ConnectError::Rejected { status: 403 }),
        );
        assert!(matches!(needs, Some(ConfigNeedsInput::TokenOnly { .. })));
    }

    #[test]
    fn refused_refresh_asks_to_sign_in_again() {
        let refused = failed(ConnectError::Refresh(OAuthError::Token {
            status: 400,
            error: Some("invalid_grant".into()),
            description: None,
        }));
        let needs = needs_input_after_connect_error(&resolved_oauth(), &refused);
        assert!(matches!(needs, Some(ConfigNeedsInput::OAuthReauth { .. })));
    }

    #[test]
    fn other_failures_need_no_input() {
        // Offline while refreshing used to read as a revoked sign-in (#14).
        let unreachable = neverlight_mail_oauth::http_client_builder()
            .build()
            .unwrap()
            .get("not a url");
        for e in [
            ConnectError::Status { status: 503 },
            ConnectError::Refresh(OAuthError::Http(unreachable.build().unwrap_err())),
            // A captive portal's redirect isn't a revoked sign-in either.
            ConnectError::Refresh(OAuthError::Redirected {
                to: "http://portal.example".into(),
            }),
        ] {
            assert!(needs_input_after_connect_error(&resolved_oauth(), &failed(e)).is_none());
        }
    }
}
