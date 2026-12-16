//! The storage policy against a fake keyring and config file.

use std::collections::HashMap;
use std::sync::Mutex;

use super::*;

// Where `Stored` keeps a token: the keyring, else the vault if it's open,
// else memory, never a file in clear text.

/// A keyring that works or doesn't, a vault that's open (`Some`) or shut,
/// and a config file that may hold a plaintext token from before.
#[derive(Default)]
struct Fake {
    keyring: Mutex<HashMap<String, String>>,
    keyring_broken: std::sync::atomic::AtomicBool,
    vault: Mutex<Option<HashMap<String, String>>>,
    vault_unreadable: std::sync::atomic::AtomicBool,
    legacy: Mutex<HashMap<String, String>>,
}

impl Fake {
    fn broken(&self, broken: bool) {
        self.keyring_broken
            .store(broken, std::sync::atomic::Ordering::SeqCst);
    }
    fn open_vault(&self) {
        *self.vault.lock().unwrap() = Some(HashMap::new());
    }
    fn in_vault(&self, id: &str) -> Option<String> {
        self.vault.lock().unwrap().as_ref()?.get(id).cloned()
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
    fn vault_get(&self, id: &str) -> Result<Option<String>, VaultError> {
        if self
            .vault_unreadable
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            return Err(VaultError::Failed("vault.age: I/O error".into()));
        }
        let vault = self.vault.lock().unwrap();
        Ok(vault.as_ref().ok_or(VaultError::Shut)?.get(id).cloned())
    }
    fn vault_set(&self, id: &str, token: &str) -> Result<(), VaultError> {
        let mut vault = self.vault.lock().unwrap();
        vault
            .as_mut()
            .ok_or(VaultError::Shut)?
            .insert(id.into(), token.into());
        Ok(())
    }
    fn vault_delete(&self, id: &str) -> Result<(), VaultError> {
        if let Some(vault) = self.vault.lock().unwrap().as_mut() {
            vault.remove(id);
        }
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

// The vault (#151): where there's no keyring and the user opened one

#[test]
fn a_token_the_keyring_wont_take_goes_to_an_open_vault_not_memory() {
    let fake = Fake::default();
    fake.broken(true);
    fake.open_vault();
    let stored = Stored::new(&fake);

    stored.set("a", "r1").unwrap();

    assert_eq!(fake.in_vault("a").as_deref(), Some("r1"));
    assert!(stored.memory().is_empty());
    assert_eq!(stored.get("a").unwrap().as_deref(), Some("r1"));
    assert!(fake.legacy.lock().unwrap().is_empty(), "nothing in clear");
}

#[test]
fn a_shut_vault_leaves_it_in_memory_as_before() {
    let fake = Fake::default();
    fake.broken(true);
    let stored = Stored::new(&fake);

    stored.set("a", "r1").unwrap();

    assert_eq!(stored.memory().get("a").map(String::as_str), Some("r1"));
}

/// A secret is in one place: the keyring taking it again deletes the
/// vault's copy, which would otherwise be read first and be stale.
#[test]
fn the_keyring_taking_a_token_deletes_the_vaults_copy() {
    let fake = Fake::default();
    fake.open_vault();
    fake.broken(true);
    let stored = Stored::new(&fake);
    stored.set("a", "r1").unwrap();
    fake.broken(false);

    stored.set("a", "r2").unwrap();

    assert_eq!(fake.in_vault("a"), None);
    assert_eq!(fake.keyring.lock().unwrap()["a"], "r2");
    assert_eq!(stored.get("a").unwrap().as_deref(), Some("r2"));
}

/// An older config's clear-text token, on a host whose keyring doesn't
/// work: it moves into the vault, and out of the config file.
#[test]
fn a_plaintext_token_from_before_moves_into_an_open_vault() {
    let fake = Fake::default();
    fake.legacy.lock().unwrap().insert("a".into(), "r1".into());
    fake.broken(true);
    fake.open_vault();
    let stored = Stored::new(&fake);

    assert_eq!(stored.get("a").unwrap().as_deref(), Some("r1"));

    assert_eq!(fake.in_vault("a").as_deref(), Some("r1"));
    assert!(fake.legacy.lock().unwrap().is_empty(), "out of the file");
    assert!(stored.memory().is_empty());
}

#[test]
fn the_vault_is_read_before_the_keyring() {
    let fake = Fake::default();
    fake.open_vault();
    fake.keyring
        .lock()
        .unwrap()
        .insert("a".into(), "older".into());
    fake.vault
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .insert("a".into(), "newer".into());

    assert_eq!(
        Stored::new(&fake).get("a").unwrap().as_deref(),
        Some("newer")
    );
}

#[test]
fn discarding_clears_the_vault_too() {
    let fake = Fake::default();
    fake.open_vault();
    fake.broken(true);
    let stored = Stored::new(&fake);
    stored.set("a", "r1").unwrap();
    fake.broken(false);

    stored.discard("a").unwrap();

    assert_eq!(fake.in_vault("a"), None);
    assert_eq!(stored.get("a"), Ok(None));
}

// Moving clear text out of an older version's config file

use crate::engine::config::{AccountCapabilities, HistorySync};

fn account(id: &str, auth: AuthBackend) -> FileAccountConfig {
    FileAccountConfig {
        id: id.into(),
        label: id.into(),
        jmap_url: "https://mail.example/jmap/session".into(),
        username: format!("{id}@example.com"),
        auth,
        email_addresses: Vec::new(),
        capabilities: AccountCapabilities::default(),
        history_sync: HistorySync::Off,
        server_identity: None,
    }
}

fn oauth(plaintext: Option<&str>) -> AuthBackend {
    AuthBackend::OAuth {
        issuer: "https://mail.example".into(),
        client_id: "c".into(),
        resource: "https://mail.example".into(),
        token_endpoint: "https://mail.example/token".into(),
        scope: None,
        refresh_token_plaintext: plaintext.map(Into::into),
    }
}

#[test]
fn a_clear_app_password_is_found_by_its_key_and_becomes_a_keyring_account() {
    let mut a = account(
        "a",
        AuthBackend::Plaintext {
            value: "fmu1-x".into(),
        },
    );
    let key = keyring::password_key("a@example.com", "https://mail.example/jmap/session");

    assert_eq!(clear_app_password(&a, "someone@else"), None);
    assert_eq!(clear_app_password(&a, &key).as_deref(), Some("fmu1-x"));
    assert!(forget_clear_app_password(&mut a, &key));
    assert!(matches!(a.auth, AuthBackend::Keyring));
    assert!(!a.auth.has_clear_text());
    assert!(!forget_clear_app_password(&mut a, &key), "nothing left");
}

#[test]
fn a_clear_refresh_token_is_found_by_account_and_dropped() {
    let mut a = account("a", oauth(Some("r1")));
    assert_eq!(clear_refresh_token(&a, "b"), None);
    assert_eq!(clear_refresh_token(&a, "a").as_deref(), Some("r1"));
    assert!(forget_clear_refresh_token(&mut a, "a"));
    assert!(!a.auth.has_clear_text());
    assert!(!forget_clear_refresh_token(&mut a, "a"));
}

#[test]
fn the_config_file_refuses_to_write_clear_text() {
    // save() runs this check first; the test doesn't call save(), so a
    // broken check can't write over the real config file.
    for auth in [
        AuthBackend::Plaintext {
            value: "fmu1-x".into(),
        },
        oauth(Some("r1")),
    ] {
        let multi = MultiAccountFileConfig {
            accounts: vec![account("ok", AuthBackend::Keyring), account("bad", auth)],
        };
        let err = multi.check_no_clear_text().expect_err("refused");
        assert!(err.contains("bad") && err.contains("clear text"), "{err}");
    }
}

#[test]
fn an_unreadable_vault_is_an_error_not_the_keyrings_older_token() {
    let fake = Fake::default();
    fake.open_vault();
    let stored = Stored::new(&fake);
    stored.set("a", "old-refresh").unwrap();
    fake.broken(true);
    stored.set("a", "new-refresh").unwrap();
    assert_eq!(fake.in_vault("a").as_deref(), Some("new-refresh"));
    fake.broken(false);
    fake.vault_unreadable
        .store(true, std::sync::atomic::Ordering::SeqCst);

    // A later run: nothing in memory, the keyring back with the old token.
    let later = Stored::new(&fake);
    let got = later.get("a");

    assert!(got.is_err(), "{got:?}");
}

#[test]
fn a_shut_vault_leaves_it_to_the_keyring() {
    let fake = Fake::default();
    let stored = Stored::new(&fake);
    stored.set("a", "r1").unwrap();
    assert_eq!(stored.get("a").unwrap().as_deref(), Some("r1"));
}
