use super::super::verify::{VerifyError, verify_reauth_in};
use super::*;
use crate::engine::account_identity::ServerIdentity;
use crate::engine::config::AccountConfig;
use crate::engine::error::ConnectError;
use crate::engine::secrets::saved_grant_in;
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

/// A server whose session is always `username`'s, with mail account `id`:
/// whoever the browser was signed in as.
async fn signs_in_as(username: &str, id: &str) -> String {
    signs_in_with_api(username, id, "http://127.0.0.1/api").await
}

async fn signs_in_with_api(username: &str, id: &str, api: &str) -> String {
    let session = serde_json::json!({
        "username": username,
        "apiUrl": api,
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
    // What a client still running sends the new token with.
    let saved = saved_grant_in(&dir, "a").expect("read").expect("a's");
    let new = grant();
    assert_eq!(
        (saved.client_id, saved.token_endpoint, saved.resource),
        (new.client_id, new.token_endpoint, new.resource)
    );
    assert_eq!(saved.scope, Some(new.scope));
    assert_eq!(saved_grant_in(&dir, "gone"), Ok(None));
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

/// The new client id and token go together, or the old ones stay together.
#[tokio::test]
async fn a_reauthorization_that_cant_be_saved_keeps_the_old_sign_in() {
    let dir = alices_config("unsaved", &signs_in_as("alice@x", "u1").await);
    let tokens = Memory::holding("a", "old-token");
    let reauth = verify_reauth_in(&dir, "a", grant()).await.expect("alice's");
    // A directory where the write's temp file goes.
    std::fs::create_dir(dir.join("config.tmp")).expect("block");

    save_reauth_in(&dir, &tokens, reauth).unwrap_err();

    assert_eq!(tokens.stored("a").as_deref(), Some("old-token"));
    assert_eq!(client_id(&dir), "c");
    let _ = std::fs::remove_dir_all(&dir);
}

/// An old entry with no identity and no name: only the user can say.
#[tokio::test]
async fn a_mailbox_nothing_can_tell_by_is_saved_only_once_confirmed() {
    let dir = alices_config("ask", &signs_in_as("bob@x", "u2").await);
    MultiAccountFileConfig::update_in(&dir, |multi| {
        let account = multi.account_mut("a")?;
        account.server_identity = None;
        account.username = String::new();
        Ok(())
    })
    .expect("older entry");
    let tokens = Memory::holding("a", "old-token");

    let reauth = verify_reauth_in(&dir, "a", grant()).await.expect("asks");
    assert!(reauth.question().expect("a question").contains("bob@x"));
    save_reauth_in(&dir, &tokens, reauth.clone()).unwrap_err();
    assert_eq!(tokens.stored("a").as_deref(), Some("old-token"));

    save_reauth_in(&dir, &tokens, reauth.confirmed()).expect("saved");
    assert_eq!(tokens.stored("a").as_deref(), Some("new-token"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Alice's unsent draft stays here when her account opens Bob's mailbox.
#[tokio::test]
async fn a_refused_connect_sends_nothing_of_the_accounts() {
    for (username, identity) in [("alice@x", true), ("", false)] {
        let api = crate::fake_jmap::FakeJmap::start().await;
        let url = signs_in_with_api("bob@x", "u2", api.base()).await;
        let dir = alices_config(&format!("draft-{identity}"), &url);
        MultiAccountFileConfig::update_in(&dir, |multi| {
            let account = multi.account_mut("a")?;
            account.username = username.into();
            if !identity {
                account.server_identity = None;
            }
            Ok(())
        })
        .expect("entry");
        let cache = crate::engine::store::CacheHandle::open_in_memory().expect("cache");
        let draft = crate::engine::drafts::Draft {
            id: crate::engine::drafts::DraftId("d1".into()),
            account_id: "a".into(),
            from: "alice@x".into(),
            to: String::new(),
            cc: String::new(),
            bcc: String::new(),
            subject: "for alice's Drafts only".into(),
            body: String::new(),
            in_reply_to: None,
            references: None,
            responds_to: None,
        };
        cache.save_draft(draft).await.expect("draft");
        let config = AccountConfig {
            jmap_url: url,
            ..AccountConfig::from_file_account(&browser("a"), "token".into())
        };

        // As every app does once connected.
        if let Ok((_, client)) = JmapSession::connect_in(&dir, &config).await {
            let _ = crate::engine::drafts::push_pending(&client, &cache, "a", "drafts").await;
        }

        assert_eq!(api.requests().len(), 0, "nothing sent to bob's mailbox");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
