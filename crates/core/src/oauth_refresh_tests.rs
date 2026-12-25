//! -08 §6.4 and §6.5 against a recording token endpoint and a store in
//! memory: what's sent, what's stored, and in which order.

use super::*;
use crate::engine::error::Recovery;
use crate::test_http::{Step, serve_each};
use crate::test_secrets::{Memory, Writes, answer, tokens};

fn grant<'a>(account_id: &'a str, endpoint: &'a str) -> Grant<'a> {
    Grant {
        account_id,
        token_endpoint: endpoint,
        client_id: "client",
        resource: "https://mail.example.com",
        scope: None,
    }
}

/// The `refresh_token` a token request carried.
fn sent(body: &[u8]) -> String {
    let body = String::from_utf8_lossy(body);
    body.split('&')
        .find_map(|p| p.strip_prefix("refresh_token="))
        .unwrap_or("")
        .to_string()
}

#[tokio::test]
async fn a_new_refresh_token_is_stored_before_the_access_token_is_used() {
    let (base, mut bodies) = serve_each(vec![tokens("a2", "r2")]).await;
    let endpoint = format!("{base}/token");
    let store = Memory::holding("rotates", "r1");

    let access = refresh(&grant("rotates", &endpoint), &store)
        .await
        .expect("refreshed")
        .access_token;
    assert_eq!(access, "a2");
    assert_eq!(store.stored("rotates").as_deref(), Some("r2"));
    assert_eq!(sent(&bodies.recv().await.unwrap()), "r1");
}

#[tokio::test]
async fn an_access_token_whose_refresh_token_cant_be_stored_isnt_used() {
    let (base, _) = serve_each(vec![tokens("a2", "r2")]).await;
    let endpoint = format!("{base}/token");
    let store = Memory {
        writes: Writes::Fail,
        ..Memory::holding("cant-store", "r1")
    };

    let err = refresh(&grant("cant-store", &endpoint), &store)
        .await
        .expect_err("not used");
    assert!(matches!(err, ConnectError::TokenStore(_)), "{err}");
    assert_eq!(err.recovery(), Recovery::RetryLater);
    assert_eq!(store.stored("cant-store").as_deref(), Some("r1"));
}

/// The user signs in again (the Masked Email offer, setup's re-auth) while
/// a renewal is waiting on the token endpoint. The sign-in is stored at
/// once, without the renewal's lock; the renewal's answer, a token of the
/// older sign-in, must not replace it (tla/Auth.tla, StoreGuard).
#[tokio::test]
async fn a_renewal_doesnt_store_over_a_sign_in_made_while_it_waited() {
    let (go, held) = tokio::sync::oneshot::channel();
    let mut reply = vec![Step::Until(held)];
    reply.extend(tokens("a2", "r2"));
    let (base, mut bodies) = serve_each(vec![reply]).await;
    let endpoint = format!("{base}/token");
    let store = Memory::holding("signs-in", "r1");

    let renewal = async {
        refresh(&grant("signs-in", &endpoint), &store)
            .await
            .expect("refreshed")
            .access_token
    };
    let sign_in = async {
        assert_eq!(sent(&bodies.recv().await.unwrap()), "r1");
        store.set("signs-in", "signed-in").expect("stored");
        go.send(()).expect("released");
    };
    let (access, ()) = tokio::join!(renewal, sign_in);

    assert_eq!(access, "a2", "the older sign-in's access token still works");
    assert_eq!(store.stored("signs-in").as_deref(), Some("signed-in"));
}

/// An account removed while its renewal waited stays removed: its new
/// refresh token isn't written back (#277).
#[tokio::test]
async fn a_renewal_doesnt_store_for_an_account_removed_while_it_waited() {
    let (go, held) = tokio::sync::oneshot::channel();
    let mut reply = vec![Step::Until(held)];
    reply.extend(tokens("a2", "r2"));
    let (base, mut bodies) = serve_each(vec![reply]).await;
    let endpoint = format!("{base}/token");
    let store = Memory::holding("removed", "r1");

    let grant = grant("removed", &endpoint);
    let renewal = refresh(&grant, &store);
    let removal = async {
        bodies.recv().await.unwrap();
        store.discard("removed").expect("discarded");
        go.send(()).expect("released");
    };
    let (renewed, ()) = tokio::join!(renewal, removal);

    renewed.expect("refreshed");
    assert_eq!(store.stored("removed"), None);
}

/// Two connects at once: the second waits, then presents the token the
/// first got, never the one the first just superseded.
#[tokio::test]
async fn refreshes_of_one_account_run_one_at_a_time() {
    let (base, mut bodies) = serve_each(vec![tokens("a2", "r2"), tokens("a3", "r3")]).await;
    let endpoint = format!("{base}/token");
    let store = Memory::holding("concurrent", "r1");
    let grant = grant("concurrent", &endpoint);

    let (first, second) = tokio::join!(refresh(&grant, &store), refresh(&grant, &store));
    first.expect("first");
    second.expect("second");

    let presented = [
        sent(&bodies.recv().await.unwrap()),
        sent(&bodies.recv().await.unwrap()),
    ];
    assert_eq!(presented, ["r1", "r2"]);
    assert_eq!(store.stored("concurrent").as_deref(), Some("r3"));
}

#[tokio::test]
async fn a_refused_refresh_token_is_discarded_and_not_tried_again() {
    for code in ["invalid_grant", "invalid_client"] {
        let account = format!("refused-{code}");
        let (base, mut bodies) = serve_each(vec![answer(
            "400 Bad Request",
            &format!(r#"{{"error":"{code}"}}"#),
        )])
        .await;
        let endpoint = format!("{base}/token");
        let store = Memory::holding(&account, "r1");

        let err = refresh(&grant(&account, &endpoint), &store)
            .await
            .expect_err(code);
        assert_eq!(err.recovery(), Recovery::NeedsCredentials, "{code}");
        assert_eq!(store.stored(&account), None, "{code}: discarded");

        let again = refresh(&grant(&account, &endpoint), &store)
            .await
            .expect_err("signed out");
        assert!(matches!(again, ConnectError::SignedOut), "{code}: {again}");
        assert_eq!(again.recovery(), Recovery::NeedsCredentials);
        bodies.recv().await.expect("the first request");
        assert!(bodies.try_recv().is_err(), "{code}: no second request");
    }
}

#[tokio::test]
async fn a_server_error_keeps_the_refresh_token() {
    let (base, _) = serve_each(vec![answer("503 Service Unavailable", "{}")]).await;
    let endpoint = format!("{base}/token");
    let store = Memory::holding("busy", "r1");

    let err = refresh(&grant("busy", &endpoint), &store)
        .await
        .expect_err("503");
    assert_eq!(err.recovery(), Recovery::RetryLater);
    assert_eq!(store.stored("busy").as_deref(), Some("r1"));
}

#[tokio::test]
async fn an_unreadable_store_sends_nothing() {
    let store = Memory {
        reads_fail: true,
        ..Memory::holding("locked", "r1")
    };
    // Nothing listens here: a request would fail as Transport instead.
    let err = refresh(&grant("locked", "http://127.0.0.1:9/token"), &store)
        .await
        .expect_err("unreadable");
    assert!(matches!(err, ConnectError::TokenStore(_)), "{err}");
}

// Across processes (#174): two apps on one keyring entry.

fn temp_dir() -> PathBuf {
    std::env::temp_dir().join(format!(
        "nm-refresh-{}",
        crate::drafts::DraftId::new().as_str()
    ))
}

/// Another process (holding the account's lock file) is renewing: this
/// one sends nothing until it's done, then sends what it stored, never the
/// token it just replaced.
#[tokio::test]
async fn a_renewal_waits_for_another_processs_and_sends_its_token() {
    let dir = temp_dir();
    let (base, mut bodies) = serve_each(vec![tokens("a3", "r3")]).await;
    let endpoint = format!("{base}/token");
    let store = Memory {
        lock_dir: Some(dir.clone()),
        ..Memory::holding("shared", "r1")
    };
    let other = crate::engine::config::open_lock_file(&lock_path(&dir, "shared")).unwrap();
    other.lock().unwrap();

    let shared = grant("shared", &endpoint);
    let (renewed, ()) = tokio::join!(refresh(&shared, &store), async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(
            bodies.try_recv().is_err(),
            "nothing sent while the other renews"
        );
        store.set("shared", "r2").unwrap(); // what the other process got
        drop(other);
    });

    assert_eq!(renewed.expect("renewed").access_token, "a3");
    assert_eq!(sent(&bodies.recv().await.unwrap()), "r2");
    assert_eq!(store.stored("shared").as_deref(), Some("r3"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A store someone else writes to after the first read: a sign-in, or a
/// process that didn't take the lock (an older version).
struct WrittenElsewhere {
    inner: Memory,
    then: &'static str,
    reads: std::sync::atomic::AtomicUsize,
}

impl SecretStore for WrittenElsewhere {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        if self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 1 {
            self.inner.set(key, self.then)?;
        }
        self.inner.get(key)
    }
    fn set(&self, key: &str, secret: &str) -> Result<(), String> {
        self.inner.set(key, secret)
    }
    fn discard(&self, key: &str) -> Result<(), String> {
        self.inner.discard(key)
    }
}

fn written_elsewhere(account: &str) -> WrittenElsewhere {
    WrittenElsewhere {
        inner: Memory::holding(account, "r1"),
        then: "r2",
        reads: Default::default(),
    }
}

fn refused() -> Vec<crate::test_http::Step> {
    answer("400 Bad Request", r#"{"error":"invalid_grant"}"#)
}

/// The token was refused as replaced, but a newer one is stored now: that
/// one is tried, and nothing is discarded for the old one's refusal.
#[tokio::test]
async fn a_refusal_never_discards_a_newer_token_stored_meanwhile() {
    let (base, mut bodies) = serve_each(vec![refused(), tokens("a3", "r3")]).await;
    let endpoint = format!("{base}/token");
    let store = written_elsewhere("raced");

    let renewed = refresh(&grant("raced", &endpoint), &store).await;

    assert_eq!(renewed.expect("the newer token works").access_token, "a3");
    let presented = [
        sent(&bodies.recv().await.unwrap()),
        sent(&bodies.recv().await.unwrap()),
    ];
    assert_eq!(presented, ["r1", "r2"]);
    assert_eq!(store.inner.stored("raced").as_deref(), Some("r3"));
}

/// The newer token refused too: it's dead as well, and discarded.
#[tokio::test]
async fn a_newer_token_refused_too_is_discarded() {
    let (base, _) = serve_each(vec![refused(), refused()]).await;
    let endpoint = format!("{base}/token");
    let store = written_elsewhere("both-dead");

    let err = refresh(&grant("both-dead", &endpoint), &store)
        .await
        .expect_err("both refused");

    assert_eq!(err.recovery(), Recovery::NeedsCredentials);
    assert_eq!(store.inner.stored("both-dead"), None);
}

/// The `scope` a token request carried, decoded.
/// The keyring locked while the server was asked, so the refused token
/// couldn't be deleted: once it's back, it isn't sent again.
#[tokio::test]
async fn a_token_refused_during_an_outage_isnt_sent_again() {
    use crate::engine::secrets::{Stored, tests::Fake};

    let (base, mut bodies) = serve_each(vec![tokens("a9", "r9")]).await;
    let endpoint = format!("{base}/token");
    let fake = Fake::default();
    let store = Stored::new(&fake);
    store.set("outage", "r1").unwrap();
    fake.broken(true);
    let invalid = OAuthError::Token {
        status: 400,
        error: Some("invalid_grant".into()),
        description: None,
    };
    give_up(&store, "outage", "r1", invalid);
    fake.broken(false);

    let signed_out = refresh(&grant("outage", &endpoint), &store).await;
    assert!(matches!(signed_out, Err(ConnectError::SignedOut)));

    Stored::new(&fake).set("outage", "theirs").unwrap();
    refresh(&grant("outage", &endpoint), &store)
        .await
        .expect("another process's sign-in");
    assert_eq!(sent(&bodies.recv().await.unwrap()), "theirs");
}

fn scope_sent(body: &[u8]) -> String {
    let body = String::from_utf8_lossy(body);
    let raw = body
        .split('&')
        .find_map(|p| p.strip_prefix("scope="))
        .unwrap_or("");
    raw.replace('+', " ")
        .replace("%3A", ":")
        .replace("%2F", "/")
        .replace("%20", " ")
}

/// #176: a renewal asks for what the sign-in was granted, so it can't
/// narrow the grant; an account from before it was kept asks for mail.
#[tokio::test]
async fn a_renewal_asks_for_the_scope_the_sign_in_was_granted() {
    let (base, mut bodies) = serve_each(vec![
        tokens("a2", "r2"),
        tokens("a3", "r3"),
        tokens("a4", "r4"),
    ])
    .await;
    let endpoint = format!("{base}/token");
    let store = Memory::holding("scoped", "r1");
    let granted = "urn:ietf:params:oauth:scope:mail https://www.fastmail.com/dev/maskedemail";

    let scoped = Grant {
        scope: Some(granted),
        ..grant("scoped", &endpoint)
    };
    refresh(&scoped, &store).await.expect("refreshed");
    assert_eq!(scope_sent(&bodies.recv().await.unwrap()), granted);

    // Renewed again as an app that read the config before the sign-in would:
    // the token keeps its own.
    let older = grant("scoped", &endpoint);
    refresh(&older, &store).await.expect("refreshed");
    assert_eq!(scope_sent(&bodies.recv().await.unwrap()), granted);

    // Signed in before the scope was kept: mail only.
    let store = Memory::holding("unscoped", "r1");
    let unscoped = grant("unscoped", &endpoint);
    refresh(&unscoped, &store).await.expect("refreshed");
    assert_eq!(scope_sent(&bodies.recv().await.unwrap()), OAUTH_SCOPE);
}

/// A store whose account is removed by another process between a renewal's
/// look at the stored token and its write (#306, tla/Removal.tla).
struct RemovedMeanwhile {
    held: Mutex<Option<String>>,
    removed: std::sync::atomic::AtomicBool,
}

impl SecretStore for RemovedMeanwhile {
    fn get(&self, _: &str) -> Result<Option<String>, String> {
        Ok(self.held.lock().unwrap().clone())
    }
    fn set(&self, _: &str, secret: &str) -> Result<(), String> {
        // The removal: the account leaves the config, then its token goes.
        self.removed
            .store(true, std::sync::atomic::Ordering::SeqCst);
        *self.held.lock().unwrap() = None;
        *self.held.lock().unwrap() = Some(secret.into());
        Ok(())
    }
    fn discard(&self, _: &str) -> Result<(), String> {
        *self.held.lock().unwrap() = None;
        Ok(())
    }
    fn account_exists(&self, _: &str) -> bool {
        !self.removed.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[tokio::test]
async fn a_token_stored_just_after_its_account_was_removed_is_discarded() {
    let (base, _) = serve_each(vec![tokens("a2", "r2")]).await;
    let endpoint = format!("{base}/token");
    let store = RemovedMeanwhile {
        held: Mutex::new(Some("r1".into())),
        removed: Default::default(),
    };
    refresh(&grant("removed-meanwhile", &endpoint), &store)
        .await
        .expect("refreshed");
    assert_eq!(store.get("").unwrap(), None, "the token came back");
}
