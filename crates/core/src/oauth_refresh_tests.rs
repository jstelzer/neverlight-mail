//! -08 §6.4 and §6.5 against a recording token endpoint and a store in
//! memory: what's sent, what's stored, and in which order.

use std::collections::HashMap;
use std::sync::Mutex;

use super::*;
use crate::engine::error::Recovery;
use crate::test_http::{Step, serve_each};

/// Whether writes to the store work.
#[derive(Clone, Copy)]
enum Writes {
    Work,
    Fail,
}

struct Memory {
    tokens: Mutex<HashMap<String, String>>,
    writes: Writes,
    reads_fail: bool,
}

impl Memory {
    fn holding(account_id: &str, token: &str) -> Self {
        Self {
            tokens: Mutex::new(HashMap::from([(account_id.into(), token.into())])),
            writes: Writes::Work,
            reads_fail: false,
        }
    }

    fn stored(&self, account_id: &str) -> Option<String> {
        self.tokens.lock().unwrap().get(account_id).cloned()
    }
}

impl RefreshTokenStore for Memory {
    fn get(&self, account_id: &str) -> Result<Option<String>, String> {
        if self.reads_fail {
            return Err("keychain locked".into());
        }
        Ok(self.stored(account_id))
    }
    fn set(&self, account_id: &str, token: &str) -> Result<(), String> {
        match self.writes {
            Writes::Work => {
                self.tokens
                    .lock()
                    .unwrap()
                    .insert(account_id.into(), token.into());
                Ok(())
            }
            Writes::Fail => Err("disk full".into()),
        }
    }
    fn discard(&self, account_id: &str) -> Result<(), String> {
        self.tokens.lock().unwrap().remove(account_id);
        Ok(())
    }
}

fn answer(status: &str, body: &str) -> Vec<Step> {
    vec![Step::text(&format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    ))]
}

fn tokens(access: &str, refresh: &str) -> Vec<Step> {
    answer(
        "200 OK",
        &format!(
            r#"{{"access_token":"{access}","token_type":"Bearer","refresh_token":"{refresh}","expires_in":3600}}"#
        ),
    )
}

fn grant<'a>(account_id: &'a str, endpoint: &'a str) -> Grant<'a> {
    Grant {
        account_id,
        token_endpoint: endpoint,
        client_id: "client",
        resource: "https://mail.example.com",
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
        .expect("refreshed");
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

// Where `Stored` keeps a token: the keyring, else memory, never a file.

/// A keyring that works or doesn't, and a config file that may hold a
/// plaintext token from before.
#[derive(Default)]
struct Fake {
    keyring: Mutex<HashMap<String, String>>,
    keyring_broken: std::sync::atomic::AtomicBool,
    legacy: Mutex<HashMap<String, String>>,
}

impl Fake {
    fn broken(&self, broken: bool) {
        self.keyring_broken
            .store(broken, std::sync::atomic::Ordering::SeqCst);
    }
    fn is_broken(&self) -> Result<(), String> {
        match self
            .keyring_broken
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            true => Err("keyring locked".into()),
            false => Ok(()),
        }
    }
}

impl Backing for &Fake {
    fn keyring_get(&self, id: &str) -> Result<Option<String>, String> {
        self.is_broken()?;
        Ok(self.keyring.lock().unwrap().get(id).cloned())
    }
    fn keyring_set(&self, id: &str, token: &str) -> Result<(), String> {
        self.is_broken()?;
        self.keyring.lock().unwrap().insert(id.into(), token.into());
        Ok(())
    }
    fn keyring_delete(&self, id: &str) -> Result<(), String> {
        self.is_broken()?;
        self.keyring.lock().unwrap().remove(id);
        Ok(())
    }
    fn legacy_get(&self, id: &str) -> Result<Option<String>, String> {
        Ok(self.legacy.lock().unwrap().get(id).cloned())
    }
    fn legacy_clear(&self, id: &str) -> Result<(), String> {
        self.legacy.lock().unwrap().remove(id);
        Ok(())
    }
}

#[test]
fn a_token_the_keyring_wont_take_is_kept_in_memory_not_written() {
    let fake = Fake::default();
    fake.broken(true);
    let stored = Stored::new(&fake);

    stored.set("a", "r1").expect("memory takes it");
    assert_eq!(stored.get("a").unwrap().as_deref(), Some("r1"));
    assert!(
        fake.legacy.lock().unwrap().is_empty(),
        "nothing in the file"
    );
}

#[test]
fn memory_wins_over_a_keyring_that_came_back_with_an_older_token() {
    let fake = Fake::default();
    let stored = Stored::new(&fake);
    stored.set("a", "r1").unwrap();
    fake.broken(true);
    stored.set("a", "r2").unwrap();
    fake.broken(false);

    assert_eq!(stored.get("a").unwrap().as_deref(), Some("r2"));
    stored.set("a", "r3").unwrap();
    assert_eq!(fake.keyring.lock().unwrap()["a"], "r3");
    assert!(stored.memory().is_empty(), "the keyring has it again");
}

#[test]
fn a_plaintext_token_from_before_is_moved_out_of_the_config_file() {
    for broken in [false, true] {
        let fake = Fake::default();
        fake.legacy.lock().unwrap().insert("a".into(), "r1".into());
        fake.broken(broken);
        let stored = Stored::new(&fake);

        assert_eq!(stored.get("a").unwrap().as_deref(), Some("r1"));
        assert!(fake.legacy.lock().unwrap().is_empty(), "broken={broken}");
        fake.broken(false);
        let kept_in = match broken {
            false => fake.keyring.lock().unwrap().get("a").cloned(),
            true => stored.memory().get("a").cloned(),
        };
        assert_eq!(kept_in.as_deref(), Some("r1"), "broken={broken}");
    }
}

#[test]
fn nothing_stored_is_signed_out_and_an_unreadable_keyring_is_an_error() {
    let fake = Fake::default();
    let stored = Stored::new(&fake);
    assert_eq!(stored.get("a"), Ok(None));
    fake.broken(true);
    assert!(stored.get("a").is_err());
}

#[test]
fn discarding_clears_memory_keyring_and_file() {
    let fake = Fake::default();
    let stored = Stored::new(&fake);
    stored.set("a", "r1").unwrap();
    fake.broken(true);
    stored.set("a", "r2").unwrap();
    fake.broken(false);
    fake.legacy.lock().unwrap().insert("a".into(), "r0".into());

    stored.discard("a").unwrap();
    assert_eq!(stored.get("a"), Ok(None));
}
