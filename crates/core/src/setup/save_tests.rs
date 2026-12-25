use super::super::verify::{VerifyError, verify_reauth_in};
use super::*;
use crate::engine::account_identity::ServerIdentity;
use crate::engine::config::AccountConfig;
use crate::engine::error::ConnectError;
use crate::engine::keyring::password_key;
use crate::engine::session::JmapSession;
use crate::test_http;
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

/// A server whose session is always `username`'s, with mail account `id`:
/// whoever the browser was signed in as.
async fn signs_in_as(username: &str, id: &str) -> String {
    let session = serde_json::json!({
        "username": username,
        "apiUrl": "http://127.0.0.1/api",
        "downloadUrl": "http://127.0.0.1/d/{accountId}/{blobId}/{name}?type={type}",
        "uploadUrl": "http://127.0.0.1/u/{accountId}",
        "eventSourceUrl": "http://127.0.0.1/e?types={types}&closeafter={closeafter}&ping={ping}",
        "state": "s",
        "capabilities": { "urn:ietf:params:jmap:core": {}, "urn:ietf:params:jmap:mail": {} },
        "accounts": { (id): {
            "name": username, "isPersonal": true, "isReadOnly": false,
            "accountCapabilities": { "urn:ietf:params:jmap:mail": {} }
        } },
        "primaryAccounts": { "urn:ietf:params:jmap:mail": id },
    });
    let base = test_http::serve_once(vec![test_http::json_response(&session)]).await;
    format!("{base}/session")
}

fn grant() -> OAuthGrant {
    OAuthGrant {
        issuer: "https://auth.example".into(),
        client_id: "new-client".into(),
        resource: URL.into(),
        token_endpoint: "https://auth.example/token".into(),
        access_token: "access".into(),
        refresh_token: "new-token".into(),
        scope: "mail".into(),
    }
}

/// A config directory holding Alice's browser account, `a`, at `jmap_url`.
fn alices_config(name: &str, jmap_url: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("nlm-reauth-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let alice = FileAccountConfig {
        jmap_url: jmap_url.into(),
        username: "alice@x".into(),
        server_identity: Some(ServerIdentity {
            username: "alice@x".into(),
            account_id: "u1".into(),
        }),
        ..browser("a")
    };
    let config = MultiAccountFileConfig {
        accounts: vec![alice],
    };
    config.create_in(&dir).expect("config");
    dir
}

fn client_id(dir: &Path) -> String {
    let config = MultiAccountFileConfig::load_in(dir).expect("read");
    match &config.expect("config").accounts[0].auth {
        PasswordBackend::OAuth { client_id, .. } => client_id.clone(),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_reauthorization_as_someone_else_changes_nothing() {
    let dir = alices_config("other", &signs_in_as("bob@x", "u2").await);
    let before = std::fs::read(dir.join("config.json")).expect("read");

    let refused = verify_reauth_in(&dir, "a", grant()).await.unwrap_err();

    let VerifyError::Invalid(why) = refused else {
        panic!("{refused:?}");
    };
    assert!(why.contains("bob@x") && why.contains("alice@x"), "{why}");
    let after = std::fs::read(dir.join("config.json")).expect("read");
    assert_eq!(after, before);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_reauthorization_of_the_same_mailbox_replaces_the_grant() {
    let dir = alices_config("same", &signs_in_as("alice@x", "u1").await);
    let tokens = Memory::holding("a", "old-token");

    let reauth = verify_reauth_in(&dir, "a", grant()).await.expect("alice's");
    assert_eq!(tokens.stored("a").as_deref(), Some("old-token"));
    save_reauth_in(&dir, &tokens, reauth).expect("saved");

    assert_eq!(tokens.stored("a").as_deref(), Some("new-token"));
    assert_eq!(client_id(&dir), "new-client");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Between the check and the save, another app removed the account, or made
/// the entry another mailbox's.
#[tokio::test]
async fn a_checked_grant_isnt_saved_to_an_account_that_changed() {
    let dir = alices_config("changed", &signs_in_as("alice@x", "u1").await);
    let tokens = Memory::holding("a", "old-token");
    let reauth = verify_reauth_in(&dir, "a", grant()).await.expect("alice's");

    MultiAccountFileConfig::update_in(&dir, |multi| {
        let identity = multi.account_mut("a")?.server_identity.as_mut();
        identity.expect("identity").account_id = "u2".into();
        Ok(())
    })
    .expect("changed");
    save_reauth_in(&dir, &tokens, reauth.clone()).unwrap_err();
    assert_eq!(tokens.stored("a").as_deref(), Some("old-token"));
    assert_eq!(client_id(&dir), "c");

    MultiAccountFileConfig::update_in(&dir, |multi| Ok(multi.remove("a"))).expect("removed");
    save_reauth_in(&dir, &tokens, reauth).unwrap_err();
    assert_eq!(tokens.stored("a").as_deref(), Some("old-token"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// However the wrong credential got there (a token replaced in settings,
/// one stored before sign-ins were checked), a connect stops at it.
#[tokio::test]
async fn a_connect_that_opens_another_mailbox_is_refused() {
    for (username, id) in [("alice@x", "u1"), ("bob@x", "u2")] {
        let url = signs_in_as(username, id).await;
        let dir = alices_config(&format!("connect-{id}"), &url);
        let config = AccountConfig {
            jmap_url: url,
            ..AccountConfig::from_file_account(&browser("a"), "token".into())
        };

        let connected = JmapSession::connect_in(&dir, &config).await;

        match (id, connected) {
            ("u1", Ok(_)) | ("u2", Err(ConnectError::OtherMailbox(_))) => {}
            (_, Ok(_)) => panic!("connected to {username}'s mailbox"),
            (_, Err(e)) => panic!("{username}: {e}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
