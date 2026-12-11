use super::*;

#[test]
fn oauth_reauthorization_preserves_configured_metadata() {
    let account: FileAccountConfig = serde_json::from_value(serde_json::json!({
        "id": "account", "label": "Mail",
        "jmap_url": "https://mail.example/jmap/session", "username": "alice",
        "auth": {"backend": "keyring"},
        "email_addresses": ["alice@example.com"],
        "capabilities": {"supports_push": true, "supports_submission": true},
        "history_sync": {"mode": "on", "max_per_mailbox": 42}
    }))
    .unwrap();
    let tokens = OAuthTokenResult {
        issuer: "https://auth.example".into(),
        client_id: "client".into(),
        token_endpoint: "https://auth.example/token".into(),
        resource: account.jmap_url.clone(),
        access_token: "new-access".into(),
        refresh_token: "new-refresh".into(),
    };
    let config = oauth_account_config(&account, tokens);
    assert_eq!(config.email_addresses, account.email_addresses);
    assert!(config.capabilities.supports_push);
    assert!(config.capabilities.supports_submission);
    assert_eq!(
        config.history_sync,
        HistorySync::On {
            max_per_mailbox: Some(42)
        }
    );
    assert_eq!(config.token(), Some("new-access"));
}
