use super::*;
use crate::engine::config::{AccountCapabilities, HistorySync};
use crate::test_secrets::Memory;

const URL: &str = "https://api.fastmail.com/jmap/session";

fn account(id: &str, username: &str, jmap_url: &str, auth: PasswordBackend) -> FileAccountConfig {
    FileAccountConfig {
        id: id.into(),
        label: "Mail".into(),
        jmap_url: jmap_url.into(),
        username: username.into(),
        auth,
        email_addresses: vec!["me@example.com".into()],
        capabilities: AccountCapabilities::default(),
        history_sync: HistorySync::Off,
        server_identity: None,
    }
}

fn token(id: &str, username: &str, jmap_url: &str) -> FileAccountConfig {
    account(id, username, jmap_url, PasswordBackend::Keyring)
}

/// A store holding a token under each of `keys`.
fn holding(keys: &[String]) -> Memory {
    let store = Memory::holding("unrelated", "x");
    for key in keys {
        store
            .tokens
            .lock()
            .unwrap()
            .insert(key.clone(), "secret".into());
    }
    store
}

#[test]
fn a_new_username_retires_the_token_kept_under_the_old_one() {
    let (old, new) = (password_key("me", URL), password_key("you", URL));
    let store = holding(&[old.clone(), new.clone()]);
    let before = token("a", "me", URL);

    retire_old_token(&store, &[token("a", "you", URL)], &before);

    assert_eq!(store.stored(&old), None, "the old key's token is gone");
    assert!(store.stored(&new).is_some(), "the new one stays");
    assert!(store.stored("unrelated").is_some());
}

#[test]
fn a_new_server_retires_the_old_token_too() {
    let other = "https://mail.example/jmap/session";
    let old = password_key("me", URL);
    let store = holding(&[old.clone(), password_key("me", other)]);

    retire_old_token(&store, &[token("a", "me", other)], &token("a", "me", URL));

    assert_eq!(store.stored(&old), None);
}

#[test]
fn a_token_another_account_still_uses_is_kept() {
    let old = password_key("me", URL);
    let store = holding(std::slice::from_ref(&old));
    let saved = [token("a", "you", URL), token("b", "me", URL)];

    retire_old_token(&store, &saved, &token("a", "me", URL));

    assert!(store.stored(&old).is_some(), "account b signs in with it");
}

#[test]
fn an_edit_that_keeps_the_sign_in_keeps_the_token() {
    let old = password_key("me", URL);
    let store = holding(std::slice::from_ref(&old));
    let before = token("a", "me", URL);
    let relabelled = FileAccountConfig {
        label: "Work".into(),
        ..before.clone()
    };

    retire_old_token(&store, &[relabelled], &before);

    assert!(store.stored(&old).is_some());
}

#[test]
fn a_browser_account_has_no_token_to_retire() {
    let store = holding(&[password_key("me", URL)]);
    let oauth = PasswordBackend::OAuth {
        issuer: "https://auth.example".into(),
        client_id: "c".into(),
        resource: URL.into(),
        token_endpoint: "https://auth.example/token".into(),
        scope: None,
        refresh_token_plaintext: None,
        tokens_carry_grant: false,
    };

    retire_old_token(&store, &[], &account("a", "me", URL, oauth));

    assert!(store.stored(&password_key("me", URL)).is_some());
}

#[test]
fn an_edit_keeps_what_changed_since_the_form_read_it() {
    let edited = FileAccountConfig {
        label: "Work".into(),
        ..token("a", "me", URL)
    };
    // Meanwhile a connect noted what the server supports.
    let mut now = token("a", "me", URL);
    now.capabilities.supports_push = true;
    let mut multi = MultiAccountFileConfig {
        accounts: vec![now],
    };

    let before = apply_edit(&mut multi, &edited).unwrap();

    assert_eq!(before.label, "Mail");
    assert_eq!(multi.accounts[0].label, "Work");
    assert!(multi.accounts[0].capabilities.supports_push);
}

#[test]
fn an_edit_doesnt_bring_a_removed_account_back() {
    let mut multi = MultiAccountFileConfig::default();
    assert!(apply_edit(&mut multi, &token("a", "me", URL)).is_err());
    assert!(multi.accounts.is_empty());
}
