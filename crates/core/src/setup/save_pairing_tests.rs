//! Two sign-ins to one account through different token endpoints: each stored
//! token goes only to the endpoint it was issued by. Saved by the real
//! re-authorization into a real config file, over a fake keyring and vault.

use super::*;
use crate::engine::oauth_refresh::refresh;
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
        let fake = Fake::default();
        fake.open_vault();
        fake.broken(true);
        let store = Stored::new(&fake);
        store.set("a", &old.secret(&old_base)).unwrap();
        fake.broken(false);
        let new = at(&new_base, "new", "new-token");
        sign_in_again(&dir, &Stored::new(VaultShut(&fake)), new).await;

        let store = Stored::new(&fake);
        let first = refresh("a", &store).await;
        let second = refresh("a", &store).await;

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
        let fake = Fake::default();
        let secret = old.secret(&old_base);
        Stored::new(&fake).set("a", &secret).unwrap();
        fake.open_vault();
        fake.broken(true);
        let new = at(&new_base, "new", "new-token");
        sign_in_again(&dir, &Stored::new(&fake), new).await;
        fake.broken(false);

        let shut = Stored::new(VaultShut(&fake));
        for _ in 0..2 {
            let refused = refresh("a", &shut).await;
            let signed_out = matches!(refused, Err(ConnectError::SignedOut));
            assert_eq!(signed_out, matches!(old, Old::Bare), "{old:?}");
        }
        assert_eq!(sent(&mut at_new), Vec::<String>::new(), "{old:?}");
        let to_old = sent(&mut at_old).len();
        assert_eq!(to_old, if signed_in(old) { 2 } else { 0 });
        assert_eq!(shut.get("a"), Ok(Some(secret)), "kept");

        // The process with the vault open has the new one, and renews it.
        let fresh = refresh("a", &Stored::new(&fake)).await;
        assert_eq!(fresh.expect("the new one").access_token, "a2");
        assert!(sent(&mut at_new)[0].contains("refresh_token=new-token"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

fn signed_in(old: Old) -> bool {
    matches!(old, Old::WithGrant)
}

/// What this session can read after an update.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Session {
    /// The old token is in the keyring.
    Keyring,
    /// It's in the vault: the keyring has none, isn't there (SSH), or is
    /// locked. Only this process's memory ever had a newer one, or a keyring
    /// it can't see has.
    VaultKeyringEmpty,
    VaultNoKeyring,
    VaultKeyringLocked,
}

/// A token from an older version is never sent, retried or after a restart,
/// whatever this session can read. It stays until the user signs in, once,
/// and the new sign-in renews.
#[tokio::test]
async fn a_token_from_an_older_version_asks_for_one_sign_in() {
    use std::sync::atomic::Ordering::SeqCst;
    for session in [
        Session::Keyring,
        Session::VaultKeyringEmpty,
        Session::VaultNoKeyring,
        Session::VaultKeyringLocked,
    ] {
        let replies = vec![tokens("a2", "new2"), tokens("a3", "new3")];
        let (base, mut bodies) = serve_each(replies).await;
        let name = format!("pair-update-{session:?}");
        let dir = alices_config(&name, &signs_in_as("alice@x", "u1").await);
        let fake = Fake::default();
        if session != Session::Keyring {
            fake.open_vault();
            fake.broken(true);
        }
        Stored::new(&fake).set("a", "old-token").unwrap();
        fake.no_keyring
            .store(session == Session::VaultNoKeyring, SeqCst);
        let unreadable = [Session::VaultNoKeyring, Session::VaultKeyringLocked];
        fake.broken(unreadable.contains(&session));

        let store = Stored::new(&fake);
        for store in [&store, &store, &Stored::new(&fake)] {
            let asked = refresh("a", store).await;
            assert!(matches!(asked, Err(ConnectError::SignedOut)), "{session:?}");
        }
        assert!(sent(&mut bodies).is_empty(), "{session:?}");
        let kept = Stored::new(&fake).get("a").unwrap();
        assert_eq!(kept.as_deref(), Some("old-token"), "{session:?}");

        sign_in_again(&dir, &store, at(&base, "new", "new-token")).await;
        refresh("a", &store).await.expect("renews");
        let restarted = refresh("a", &Stored::new(&fake)).await;
        assert_eq!(restarted.expect("renews").access_token, "a3");
        let sent = sent(&mut bodies);
        assert!(sent[0].contains("refresh_token=new-token"), "{sent:?}");
        assert!(sent[1].contains("refresh_token=new2"), "{sent:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Never printed, whatever it's in.
#[test]
fn a_token_kept_with_its_grant_isnt_in_debug() {
    let secret = refresh_secret(&at("https://auth.example", "c", "r1")).unwrap();
    let kept = Issued::read(&secret);
    assert!(matches!(&kept, Kept::WithGrant(issued) if issued.token == "r1"));
    assert!(!format!("{kept:?}").contains("r1"));
}
