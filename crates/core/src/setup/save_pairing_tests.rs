//! Two sign-ins to one account through different token endpoints: each stored
//! token goes only to the endpoint it was issued by. Saved by the real
//! re-authorization into a real config file, over a fake keyring and vault.

use super::*;
use crate::engine::oauth_refresh::{Fresh, Grant, refresh};
use crate::engine::secrets::tests::{Fake, shared::VaultShut};
use crate::engine::secrets::{Backing, Kept, Stored};
use crate::test_http::{Step, serve_each};
use crate::test_secrets::{answer, tokens};

type Sent = tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>;

/// How the old token was stored.
#[derive(Clone, Copy, Debug)]
enum Old {
    /// By a version that kept only the token.
    Bare,
    WithGrant,
}

fn at(endpoint: &str, client: &str, token: &str) -> OAuthGrant {
    OAuthGrant {
        token_endpoint: format!("{endpoint}/token"),
        client_id: client.into(),
        refresh_token: token.into(),
        ..grant()
    }
}

impl Old {
    fn secret(self, endpoint: &str) -> String {
        match self {
            Self::Bare => "old-token".into(),
            Self::WithGrant => refresh_secret(&at(endpoint, "old", "old-token")).unwrap(),
        }
    }
}

fn refused() -> Vec<Step> {
    answer("400 Bad Request", r#"{"error":"unauthorized_client"}"#)
}

/// As a process that just started: with the config file's grant.
async fn restarted(store: &Stored<impl Backing>, dir: &Path) -> Result<Fresh, ConnectError> {
    let config = MultiAccountFileConfig::load_in(dir).unwrap().unwrap();
    let PasswordBackend::OAuth {
        client_id,
        token_endpoint,
        resource,
        ..
    } = &config.accounts[0].auth
    else {
        panic!("a browser account");
    };
    let grant = Grant {
        account_id: "a",
        token_endpoint,
        client_id,
        resource,
        scope: None,
    };
    refresh(&grant, store).await
}

fn sent(bodies: &mut Sent) -> Vec<String> {
    std::iter::from_fn(|| bodies.try_recv().ok())
        .map(|body| String::from_utf8(body).unwrap())
        .collect()
}

async fn sign_in_again(dir: &Path, store: &Stored<impl Backing>, new: OAuthGrant) {
    let reauth = verify_reauth_in(dir, "a", new).await.expect("alice's");
    save_reauth_in(dir, store, reauth).expect("saved");
}

/// The old token in the vault; the new sign-in, with the vault shut, in the
/// keyring.
#[tokio::test]
async fn an_old_vault_token_never_reaches_the_new_endpoint() {
    for old in [Old::Bare, Old::WithGrant] {
        let (old_base, mut at_old) = serve_each(vec![refused(), refused()]).await;
        let (new_base, mut at_new) = serve_each(vec![tokens("a2", "new2")]).await;
        let name = format!("pair-vault-{old:?}");
        let dir = alices_config(&name, &signs_in_as("alice@x", "u1").await);
        let fake = Fake::with_config(&dir);
        fake.open_vault();
        fake.broken(true);
        let store = Stored::new(&fake);
        store.set("a", &old.secret(&old_base)).unwrap();
        fake.broken(false);
        let new = at(&new_base, "new", "new-token");
        sign_in_again(&dir, &Stored::new(VaultShut(&fake)), new).await;

        let store = Stored::new(&fake);
        let first = restarted(&store, &dir).await;
        let second = restarted(&store, &dir).await;

        match old {
            // The new sign-in's is used at once, and renewed.
            Old::Bare => {
                assert_eq!(first.expect("the new one").access_token, "a2");
                assert!(sent(&mut at_old).is_empty());
                let at_new = sent(&mut at_new);
                assert!(at_new[0].contains("refresh_token=new-token"), "{at_new:?}");
                assert!(at_new[0].contains("client_id=new"), "{at_new:?}");
                assert!(at_new.iter().all(|b| !b.contains("old-token")));
            }
            // It goes on where it was issued, whatever that answers.
            Old::WithGrant => {
                assert!(first.is_err() && second.is_err());
                let at_old = sent(&mut at_old);
                assert_eq!(at_old.len(), 2);
                assert!(at_old.iter().all(|b| b.contains("client_id=old")));
                assert!(sent(&mut at_new).is_empty());
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The other way round: the old token in the keyring, and the new sign-in in a
/// vault this process hasn't opened.
#[tokio::test]
async fn an_old_keyring_token_never_reaches_the_new_endpoint() {
    for old in [Old::Bare, Old::WithGrant] {
        let (old_base, mut at_old) = serve_each(vec![refused(), refused()]).await;
        let (new_base, mut at_new) = serve_each(vec![tokens("a2", "new2")]).await;
        let name = format!("pair-keyring-{old:?}");
        let dir = alices_config(&name, &signs_in_as("alice@x", "u1").await);
        let fake = Fake::with_config(&dir);
        let secret = old.secret(&old_base);
        Stored::new(&fake).set("a", &secret).unwrap();
        fake.open_vault();
        fake.broken(true);
        let new = at(&new_base, "new", "new-token");
        sign_in_again(&dir, &Stored::new(&fake), new).await;
        fake.broken(false);

        let shut = Stored::new(VaultShut(&fake));
        for _ in 0..2 {
            let refused = restarted(&shut, &dir).await;
            let signed_out = matches!(refused, Err(ConnectError::SignedOut));
            assert_eq!(signed_out, matches!(old, Old::Bare), "{old:?}");
        }
        assert_eq!(sent(&mut at_new), Vec::<String>::new(), "{old:?}");
        let to_old = sent(&mut at_old).len();
        assert_eq!(to_old, if signed_in(old) { 2 } else { 0 });
        assert_eq!(shut.get("a"), Ok(Some(secret)), "kept");

        // The process with the vault open has the new one, and renews it.
        let fresh = restarted(&Stored::new(&fake), &dir).await;
        assert_eq!(fresh.expect("the new one").access_token, "a2");
        assert!(sent(&mut at_new)[0].contains("refresh_token=new-token"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

fn signed_in(old: Old) -> bool {
    matches!(old, Old::WithGrant)
}

/// After an update: the only stored token has no grant, and nobody signed in
/// since, so the config's is its. It's stored with it from then on.
#[tokio::test]
async fn a_token_from_before_the_update_keeps_working() {
    let (base, mut bodies) = serve_each(vec![tokens("a2", "r2")]).await;
    let dir = alices_config("pair-update", &signs_in_as("alice@x", "u1").await);
    token_endpoint_at(&dir, &base);
    let fake = Fake::with_config(&dir);
    Stored::new(&fake).set("a", "r1").unwrap();

    let fresh = restarted(&Stored::new(&fake), &dir).await;

    assert_eq!(fresh.expect("works").access_token, "a2");
    assert!(sent(&mut bodies)[0].contains("refresh_token=r1"));
    let stored = Stored::new(&fake).get("a").unwrap().unwrap();
    let Kept::WithGrant(issued) = Issued::read(&stored) else {
        panic!("without its grant");
    };
    assert_eq!(issued.token, "r2");
    assert_eq!(issued.grant.token_endpoint, format!("{base}/token"));
    assert!(!format!("{issued:?}").contains("r2"), "never printed");
    let _ = std::fs::remove_dir_all(&dir);
}

/// After an update, with two different tokens and no grant on either: nothing
/// is sent, and both stay.
#[tokio::test]
async fn two_tokens_without_grants_are_not_guessed_between() {
    let dir = alices_config("pair-two", &signs_in_as("alice@x", "u1").await);
    let fake = Fake::with_config(&dir);
    Stored::new(&fake).set("a", "r0").unwrap();
    fake.open_vault();
    fake.broken(true);
    Stored::new(&fake).set("a", "r1").unwrap();
    fake.broken(false);

    let store = Stored::new(&fake);
    for _ in 0..2 {
        let asked = restarted(&store, &dir).await;
        assert!(matches!(asked, Err(ConnectError::SignedOut)));
    }

    assert_eq!(fake.in_vault("a").as_deref(), Some("r1"));
    let in_keyring = Stored::new(VaultShut(&fake)).get("a").unwrap();
    assert_eq!(in_keyring.as_deref(), Some("r0"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// After an update, with the keyring locked: it may hold another token, so
/// the user is asked rather than shown a storage error for good. Once it can
/// be read and has none, the vault's is used.
#[tokio::test]
async fn a_token_without_a_grant_waits_for_a_locked_keyring() {
    let dir = alices_config("pair-locked", &signs_in_as("alice@x", "u1").await);
    let (base, mut bodies) = serve_each(vec![tokens("a2", "r2")]).await;
    token_endpoint_at(&dir, &base);
    let fake = Fake::with_config(&dir);
    fake.open_vault();
    fake.broken(true);
    Stored::new(&fake).set("a", "r1").unwrap();
    let store = Stored::new(&fake);

    let asked = restarted(&store, &dir).await;
    assert!(matches!(asked, Err(ConnectError::SignedOut)));
    assert!(sent(&mut bodies).is_empty());

    fake.broken(false);
    restarted(&store, &dir).await.expect("r1 works");
    let _ = std::fs::remove_dir_all(&dir);
}

fn token_endpoint_at(dir: &Path, base: &str) {
    MultiAccountFileConfig::update_in(dir, |config| {
        if let PasswordBackend::OAuth { token_endpoint, .. } = &mut config.accounts[0].auth {
            *token_endpoint = format!("{base}/token");
        }
        Ok(())
    })
    .unwrap();
}
