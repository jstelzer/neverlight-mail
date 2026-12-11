use super::*;

#[test]
fn missing_credentials_use_the_configured_auth_backend() {
    for backend in ["oauth", "keyring"] {
        let result = AccountResolution {
            accounts: Vec::new(),
            failures: vec![AccountResolutionError {
                account_id: "account".into(),
                label: "Mail".into(),
                jmap_url: "https://mail.example/jmap/session".into(),
                username: "alice".into(),
                auth_backend: backend.into(),
                error: "No refresh token in keyring or config".into(),
            }],
        };
        let input = accounts_or_input(result).unwrap_err();
        if backend == "oauth" {
            assert!(matches!(input, ConfigNeedsInput::OAuthReauth { .. }));
        } else {
            assert!(matches!(input, ConfigNeedsInput::TokenOnly { .. }));
        }
    }
}
