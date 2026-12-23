use super::*;
use crate::engine::keyring::password_key;
use crate::test_secrets::Memory;

const URL: &str = "https://mail.example/jmap/session";

fn account(id: &str, auth: PasswordBackend) -> FileAccountConfig {
    FileAccountConfig {
        id: id.into(),
        label: "Mail".into(),
        jmap_url: URL.into(),
        username: "me".into(),
        auth,
        email_addresses: Vec::new(),
        capabilities: AccountCapabilities::default(),
        history_sync: HistorySync::Off,
        server_identity: None,
    }
}

fn browser(id: &str) -> FileAccountConfig {
    let auth = PasswordBackend::OAuth {
        issuer: "https://auth.example".into(),
        client_id: "c".into(),
        resource: URL.into(),
        token_endpoint: "https://auth.example/token".into(),
        scope: None,
        refresh_token_plaintext: None,
    };
    account(id, auth)
}

/// Stored for an account another app removed before it could be saved.
#[test]
fn a_credential_no_saved_account_uses_is_forgotten() {
    let key = password_key("me", URL);
    let (passwords, tokens) = (Memory::holding(&key, "p"), Memory::holding("a", "t"));

    forget_unused(
        &passwords,
        &tokens,
        &[],
        &account("a", PasswordBackend::Keyring),
    );
    assert_eq!(passwords.stored(&key), None);
    assert!(tokens.stored("a").is_some());

    forget_unused(&passwords, &tokens, &[], &browser("a"));
    assert_eq!(tokens.stored("a"), None);
}

/// The save itself failed: the account is still there, and signs in with it.
#[test]
fn a_credential_a_saved_account_uses_is_kept() {
    let key = password_key("me", URL);
    let (passwords, tokens) = (Memory::holding(&key, "p"), Memory::holding("a", "t"));
    let token = account("a", PasswordBackend::Keyring);

    forget_unused(&passwords, &tokens, std::slice::from_ref(&token), &token);
    forget_unused(&passwords, &tokens, &[browser("a")], &browser("a"));

    assert!(passwords.stored(&key).is_some());
    assert!(tokens.stored("a").is_some());
}
