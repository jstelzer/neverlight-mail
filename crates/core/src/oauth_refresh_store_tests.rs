//! Refreshing against the real store policy (`Stored`), over a fake keyring
//! and vault shared by two processes: which token is sent, to whom, and as
//! which client.

use super::*;
use crate::engine::secrets::tests::{Fake, shared::VaultShut};
use crate::engine::secrets::{Backing, Stored};
use crate::test_http::{Step, serve_each};
use crate::test_secrets::{answer, tokens};

type Sent = tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>;

/// The refresh token and client id of the next token request.
fn next(bodies: &mut Sent) -> Option<(String, String)> {
    let body = String::from_utf8(bodies.try_recv().ok()?).unwrap();
    let field = |name: &str| {
        let found = body.split('&').find_map(|p| p.strip_prefix(name));
        found.unwrap_or_default().to_string()
    };
    Some((field("refresh_token="), field("client_id=")))
}

fn sent(token: &str, client: &str) -> Option<(String, String)> {
    Some((token.into(), client.into()))
}

fn refused() -> Vec<Step> {
    answer("400 Bad Request", r#"{"error":"invalid_grant"}"#)
}

fn issued(endpoint: &str, client: &str) -> IssuedTo {
    IssuedTo {
        token_endpoint: endpoint.into(),
        client_id: client.into(),
        resource: "https://mail.example.com".into(),
        scope: None,
    }
}

/// `token` as it's stored, with its grant.
fn kept(token: &str, grant: &IssuedTo) -> String {
    let token = token.into();
    let grant = grant.clone();
    Issued { token, grant }.secret().unwrap()
}

fn token_in(store: &Stored<impl Backing>, id: &str) -> Option<String> {
    store.get(id).unwrap().map(|s| Issued::token_in(&s))
}

/// As a running client asks: with the grant it read when it started.
async fn refresh_as<B: Backing>(
    store: &Stored<B>,
    account_id: &str,
    grant: &IssuedTo,
) -> Result<Fresh, ConnectError> {
    let grant = Grant {
        account_id,
        token_endpoint: &grant.token_endpoint,
        client_id: &grant.client_id,
        resource: &grant.resource,
        scope: None,
    };
    refresh(&grant, store).await
}

/// Ours is in the vault. Another process, with the vault shut, signed in
/// again as a new client. Ours goes on as the old client; once it's refused,
/// the next refresh sends theirs as the new one.
#[tokio::test]
async fn each_token_is_sent_as_the_client_it_was_issued_to() {
    let steps = vec![tokens("a2", "r2"), refused(), tokens("b2", "theirs2")];
    let (base, mut bodies) = serve_each(steps).await;
    let old = issued(&format!("{base}/token"), "old");
    let fake = Fake::default();
    fake.open_vault();
    fake.broken(true);
    let ours = Stored::new(&fake);
    ours.set("two-clients", &kept("r1", &old)).unwrap();

    refresh_as(&ours, "two-clients", &old).await.expect("r1");
    assert_eq!(next(&mut bodies), sent("r1", "old"));

    fake.broken(false);
    Stored::new(VaultShut(&fake))
        .set(
            "two-clients",
            &kept("theirs", &issued(&old.token_endpoint, "new")),
        )
        .unwrap();

    let refused = refresh_as(&ours, "two-clients", &old).await;
    assert!(matches!(refused, Err(ConnectError::Refresh(_))));
    assert_eq!(next(&mut bodies), sent("r2", "old"));

    let fresh = refresh_as(&ours, "two-clients", &old).await;
    assert_eq!(fresh.expect("theirs works").access_token, "b2");
    assert_eq!(next(&mut bodies), sent("theirs", "new"));
    let stored = token_in(&Stored::new(&fake), "two-clients");
    assert_eq!(stored.as_deref(), Some("theirs2"));
}

/// The server moved with the new sign-in: its token never goes to the old
/// token endpoint.
#[tokio::test]
async fn a_newer_sign_ins_token_goes_only_to_its_own_endpoint() {
    let (old_base, mut at_old) = serve_each(vec![]).await;
    let (new_base, mut at_new) = serve_each(vec![tokens("b2", "theirs2")]).await;
    let old = issued(&format!("{old_base}/token"), "old");
    let fake = Fake::default();
    let ours = Stored::new(&fake);
    ours.set("moved", "r1").unwrap();
    let new = issued(&format!("{new_base}/token"), "new");
    let theirs = kept("theirs", &new);
    Stored::new(&fake).set("moved", &theirs).unwrap();

    refresh_as(&ours, "moved", &old).await.expect("theirs");

    assert_eq!(next(&mut at_new), sent("theirs", "new"));
    assert_eq!(next(&mut at_old), None);
}

/// The store that can't be read once the server has answered.
#[derive(Clone, Copy, Debug)]
enum Fails {
    Keyring,
    Vault,
}

/// The server replaced the token, and then the store couldn't be read. The old
/// token is never sent again, and the new one is stored once it can be.
#[tokio::test]
async fn a_token_replaced_during_an_outage_isnt_sent_again() {
    for fails in [Fails::Keyring, Fails::Vault] {
        let (base, mut bodies) = serve_each(vec![tokens("a3", "r3")]).await;
        let grant = issued(&format!("{base}/token"), "client");
        let id = format!("lost-{fails:?}");
        let fake = Fake::default();
        if let Fails::Vault = fails {
            fake.open_vault();
            fake.broken(true);
        }
        let store = Stored::new(&fake);
        store.set(&id, "r1").unwrap();
        fake.broken(false);
        let works = |works: bool| match fails {
            Fails::Keyring => fake.broken(!works),
            Fails::Vault => fake.vault_reads(works),
        };

        assert_eq!(store.get(&id).unwrap().as_deref(), Some("r1"));
        works(false);
        store_over(&store, &id, "r1", "r2").expect("kept in memory");
        assert_eq!(store.get(&id).unwrap().as_deref(), Some("r2"), "{fails:?}");
        works(true);

        // A crash from here on loses nothing.
        store.finish_discard(&id).unwrap();
        let other = Stored::new(&fake);
        assert_eq!(other.get(&id).unwrap().as_deref(), Some("r2"), "{fails:?}");
        assert_eq!(fake.in_vault(&id), None, "the old one is gone");

        refresh_as(&store, &id, &grant).await.expect("r2 works");
        assert_eq!(next(&mut bodies), sent("r2", "client"), "{fails:?}");
        assert_eq!(next(&mut bodies), None);
    }
}

/// As above, but another process signed in before ours could be stored.
#[tokio::test]
async fn a_sign_in_made_before_a_replacement_is_stored_stays() {
    let fake = Fake::default();
    let store = Stored::new(&fake);
    store.set("overtaken", "r1").unwrap();
    fake.broken(true);
    store_over(&store, "overtaken", "r1", "r2").unwrap();
    fake.broken(false);
    Stored::new(&fake).set("overtaken", "theirs").unwrap();

    store.finish_discard("overtaken").unwrap();

    let stored = Stored::new(&fake).get("overtaken").unwrap();
    assert_eq!(stored.as_deref(), Some("theirs"));
    let used = store.get("overtaken").unwrap();
    assert_eq!(used.as_deref(), Some("theirs"), "here too");
}

/// As above, but another process removed the account meanwhile.
#[tokio::test]
async fn a_replacement_isnt_stored_for_a_removed_account() {
    let fake = Fake::default();
    let store = Stored::new(&fake);
    store.set("removed", "r1").unwrap();
    fake.broken(true);
    store_over(&store, "removed", "r1", "r2").unwrap();
    fake.broken(false);
    fake.removed
        .store(true, std::sync::atomic::Ordering::SeqCst);
    Stored::new(&fake).discard("removed").unwrap();

    store.finish_discard("removed").unwrap();

    assert_eq!(Stored::new(&fake).get("removed"), Ok(None));
    assert_eq!(store.get("removed"), Ok(None));
}

/// The credential's lock can't be had once the server has replaced the token.
#[tokio::test]
async fn a_token_replaced_while_the_lock_is_unavailable_isnt_sent_again() {
    let dir = std::env::temp_dir().join(format!("nl-refresh-lock-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut fake = Fake::default();
    Stored::new(&fake).set("unlocked", "r1").unwrap();
    // A file, so no lock file can be made in it.
    let not_a_dir = dir.join("file");
    std::fs::write(&not_a_dir, "").unwrap();
    fake.lock_dir = Some(not_a_dir.clone());
    let store = Stored::new(&fake);

    store_over(&store, "unlocked", "r1", "r2").expect("kept in memory");
    assert_eq!(store.get("unlocked").unwrap().as_deref(), Some("r2"));

    std::fs::remove_file(&not_a_dir).unwrap();
    std::fs::create_dir(&not_a_dir).unwrap();
    store.finish_discard("unlocked").unwrap();
    let stored = Stored::new(&fake).get("unlocked").unwrap();
    assert_eq!(stored.as_deref(), Some("r2"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The keyring has a token from before the vault's, which this process never
/// read: it isn't taken for a later sign-in once the vault is back.
#[tokio::test]
async fn an_older_keyring_token_isnt_taken_for_a_later_sign_in() {
    let fake = Fake::default();
    Stored::new(&fake).set("older", "r0").unwrap();
    fake.open_vault();
    fake.broken(true);
    Stored::new(&fake).set("older", "r1").unwrap();
    fake.broken(false);
    let store = Stored::new(&fake);
    assert_eq!(store.get("older").unwrap().as_deref(), Some("r1"));

    fake.vault_reads(false);
    store_over(&store, "older", "r1", "r2").unwrap();
    fake.vault_reads(true);
    store.finish_discard("older").unwrap();

    assert_eq!(store.get("older").unwrap().as_deref(), Some("r2"));
    assert_eq!(fake.in_vault("older").as_deref(), Some("r2"));
    let in_keyring = Stored::new(VaultShut(&fake)).get("older").unwrap();
    assert_eq!(in_keyring.as_deref(), Some("r0"), "not ours to delete");
}

/// A sign-in made here while the renewal waited, whether the keyring took it
/// or only memory has it, stays when the renewal then can't have the lock.
#[tokio::test]
async fn a_replacement_kept_for_now_isnt_kept_over_a_sign_in() {
    for broken in [true, false] {
        let fake = Fake::default();
        fake.broken(broken);
        let store = Stored::new(&fake);
        store.set("signed-in", "r1").unwrap();
        store.set("signed-in", "theirs").unwrap();

        assert!(store.keep_for_now("signed-in", "r1", "r2"));

        let used = store.get("signed-in").unwrap();
        assert_eq!(used.as_deref(), Some("theirs"), "keyring broken: {broken}");
        fake.broken(false);
        store.finish_discard("signed-in").unwrap();
        let stored = Stored::new(&fake).get("signed-in").unwrap();
        assert_eq!(stored.as_deref(), Some("theirs"));
    }
}

/// The credential's lock can't be had when the server refuses the token: it
/// isn't sent again, and is deleted once the lock works.
#[tokio::test]
async fn a_token_refused_while_the_lock_is_unavailable_isnt_sent_again() {
    let (base, mut bodies) = serve_each(vec![tokens("a9", "r9")]).await;
    let grant = issued(&format!("{base}/token"), "client");
    let dir = std::env::temp_dir().join(format!("nl-refused-lock-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut fake = Fake::default();
    Stored::new(&fake).set("refused", "r1").unwrap();
    // A file, so no lock file can be made in it.
    let lock_dir = dir.join("file");
    std::fs::write(&lock_dir, "").unwrap();
    fake.lock_dir = Some(lock_dir.clone());
    let store = Stored::new(&fake);
    let invalid = OAuthError::Token {
        status: 400,
        error: Some("invalid_grant".into()),
        description: None,
    };

    give_up(&store, "refused", "r1", invalid);
    let stored = Stored::new(&fake).get("refused").unwrap();
    assert_eq!(stored.as_deref(), Some("r1"), "couldn't be deleted");

    std::fs::remove_file(&lock_dir).unwrap();
    std::fs::create_dir(&lock_dir).unwrap();
    let signed_out = refresh_as(&store, "refused", &grant).await;
    assert!(matches!(signed_out, Err(ConnectError::SignedOut)));
    assert_eq!(next(&mut bodies), None);
    assert_eq!(Stored::new(&fake).get("refused"), Ok(None));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A sign-in made here and undone (the config couldn't be saved), or older
/// than the token being renewed, is no reason to drop the renewed one.
#[tokio::test]
async fn an_undone_or_older_sign_in_doesnt_cost_the_renewed_token() {
    let fake = Fake::default();
    let store = Stored::new(&fake);
    store.set("undone", "r1").unwrap();
    assert_eq!(store.get("undone").unwrap().as_deref(), Some("r1"));
    let failed: Result<(), String> =
        crate::engine::secrets::store_for(&store, "undone", "undone", || Err("disk full".into()));
    failed.unwrap_err();
    assert!(store.keep_for_now("undone", "r1", "r2"));
    assert_eq!(store.get("undone").unwrap().as_deref(), Some("r2"));

    let fake = Fake::default();
    fake.open_vault();
    let store = Stored::new(&fake);
    store.set("older", "mine").unwrap();
    fake.broken(true);
    Stored::new(&fake).set("older", "r1").unwrap();
    fake.broken(false);
    assert_eq!(store.get("older").unwrap().as_deref(), Some("r1"));
    assert!(store.keep_for_now("older", "r1", "r2"));
    assert_eq!(store.get("older").unwrap().as_deref(), Some("r2"));
}

/// A sign-in only memory has, then one that failed and was undone: the first
/// is still newer than the renewal.
#[tokio::test]
async fn an_undone_sign_in_leaves_the_one_before_it() {
    let fake = Fake::default();
    fake.broken(true);
    let store = Stored::new(&fake);
    store.set("before", "r1").unwrap();
    store.set("before", "theirs").unwrap();
    let failed: Result<(), String> =
        crate::engine::secrets::store_for(&store, "before", "undone", || Err("disk full".into()));
    failed.unwrap_err();

    assert!(store.keep_for_now("before", "r1", "r2"));

    assert_eq!(store.get("before").unwrap().as_deref(), Some("theirs"));
}

/// Undoing a sign-in puts an older secret back in the keyring: that isn't a
/// later sign-in either.
#[tokio::test]
async fn what_an_undone_sign_in_put_back_isnt_a_later_one() {
    let fake = Fake::default();
    fake.open_vault();
    let store = Stored::new(&fake);
    Stored::new(&fake).set("put-back", "r0").unwrap();
    fake.broken(true);
    Stored::new(&fake).set("put-back", "r1").unwrap();
    fake.broken(false);
    assert_eq!(store.get("put-back").unwrap().as_deref(), Some("r1"));
    let failed: Result<(), String> =
        crate::engine::secrets::store_for(&store, "put-back", "undone", || Err("disk full".into()));
    failed.unwrap_err();
    assert!(store.keep_for_now("put-back", "r1", "r2"));

    store.finish_discard("put-back").unwrap();

    assert_eq!(store.get("put-back").unwrap().as_deref(), Some("r2"));
    assert_eq!(fake.in_vault("put-back").as_deref(), Some("r2"));
}

/// Another process's sign-in was read here after the renewal began, and then
/// the user signed in here: that's still newer than what the renewal got.
#[tokio::test]
async fn a_sign_in_here_replaces_every_token_used_before_it() {
    let fake = Fake::default();
    let store = Stored::new(&fake);
    store.set("both", "r1").unwrap();
    assert_eq!(store.get("both").unwrap().as_deref(), Some("r1"));
    Stored::new(&fake).set("both", "theirs").unwrap();
    assert_eq!(store.get("both").unwrap().as_deref(), Some("theirs"));
    store.set("both", "mine").unwrap();

    assert!(store.keep_for_now("both", "r1", "r2"));

    assert_eq!(store.get("both").unwrap().as_deref(), Some("mine"));
}

/// Undoing a sign-in while the keyring can't be read doesn't forget what was
/// in it, so a later sign-in there is still recognised.
#[tokio::test]
async fn a_later_sign_in_is_recognised_after_an_undone_one() {
    let fake = Fake::default();
    let store = Stored::new(&fake);
    store.set("later", "r1").unwrap();
    assert_eq!(store.get("later").unwrap().as_deref(), Some("r1"));
    fake.broken(true);
    let failed: Result<(), String> =
        crate::engine::secrets::store_for(&store, "later", "undone", || Err("disk full".into()));
    failed.unwrap_err();
    assert!(store.keep_for_now("later", "r1", "r2"));
    fake.broken(false);
    Stored::new(&fake).set("later", "theirs").unwrap();

    store.finish_discard("later").unwrap();

    assert_eq!(store.get("later").unwrap().as_deref(), Some("theirs"));
}

/// The token sent was the keyring's, chosen over an older one without a grant
/// in the vault. A sign-in made here before the server answers still wins.
#[tokio::test]
async fn a_sign_in_here_wins_over_a_renewal_of_the_token_chosen_instead() {
    for vault_reads in [true, false] {
        let grant = issued("http://127.0.0.1:9/token", "client");
        let fake = Fake::default();
        fake.open_vault();
        fake.broken(true);
        Stored::new(&fake).set("chosen", "bare").unwrap();
        fake.broken(false);
        let other = Stored::new(VaultShut(&fake));
        other.set("chosen", &kept("r1", &grant)).unwrap();
        let store = Stored::new(&fake);
        let asked = Grant {
            account_id: "chosen",
            token_endpoint: &grant.token_endpoint,
            client_id: &grant.client_id,
            resource: &grant.resource,
            scope: None,
        };
        let sending = to_send(&store, &asked).unwrap().expect("the keyring's");
        assert_eq!(sending.issued.token, "r1");

        other.set("chosen", &kept("theirs", &grant)).unwrap();
        assert_eq!(token_in(&store, "chosen").as_deref(), Some("theirs"));
        store.set("chosen", &kept("mine", &grant)).unwrap();
        fake.vault_reads(vault_reads);
        assert!(store.keep_for_now("chosen", &sending.secret, &kept("r2", &grant)));
        fake.vault_reads(true);

        assert_eq!(token_in(&store, "chosen").as_deref(), Some("mine"));
        store.finish_discard("chosen").unwrap();
        let stored = token_in(&Stored::new(&fake), "chosen");
        assert_eq!(stored.as_deref(), Some("mine"));
    }
}
