//! The storage policy against a fake keyring and config file.

use std::collections::HashMap;
use std::sync::Mutex;

use super::*;
use crate::engine::config::MultiAccountFileConfig;

// Where `Stored` keeps a token: the keyring, else the vault if it's open,
// else memory, never a file in clear text.

/// The key waited for, and what to run then.
type WhenStored = (String, Box<dyn FnOnce() + Send>);

/// A keyring that works or doesn't, and a vault that's open (`Some`) or shut.
#[derive(Default)]
pub(crate) struct Fake {
    keyring: Mutex<HashMap<String, String>>,
    keyring_broken: std::sync::atomic::AtomicBool,
    vault: Mutex<Option<HashMap<String, String>>>,
    vault_unreadable: std::sync::atomic::AtomicBool,
    when_stored: Mutex<Option<WhenStored>>,
    /// The host has no keyring at all.
    pub(crate) no_keyring: std::sync::atomic::AtomicBool,
    pub(crate) lock_dir: Option<PathBuf>,
}

impl Fake {
    pub(crate) fn unreadable_vault(&self) {
        self.vault_unreadable
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
    /// Run `then` once the keyring takes a secret for `key`.
    pub(crate) fn when_stored(&self, key: &str, then: impl FnOnce() + Send + 'static) {
        *self.when_stored.lock().unwrap() = Some((key.into(), Box::new(then)));
    }
    pub(crate) fn broken(&self, broken: bool) {
        self.keyring_broken
            .store(broken, std::sync::atomic::Ordering::SeqCst);
    }
    pub(crate) fn open_vault(&self) {
        *self.vault.lock().unwrap() = Some(HashMap::new());
    }
    pub(crate) fn in_vault(&self, id: &str) -> Option<String> {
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
    fn keyring_missing(&self) -> bool {
        self.no_keyring.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn lock_dir(&self) -> Option<PathBuf> {
        self.lock_dir.clone()
    }
    fn keyring_get(&self, id: &str) -> Result<Option<String>, String> {
        self.is_broken()?;
        Ok(self.keyring.lock().unwrap().get(id).cloned())
    }
    fn keyring_set(&self, id: &str, token: &str) -> Result<(), String> {
        self.is_broken()?;
        self.keyring.lock().unwrap().insert(id.into(), token.into());
        let due = self
            .when_stored
            .lock()
            .unwrap()
            .take_if(|(key, _)| key.as_str() == id);
        if let Some((_, then)) = due {
            then();
        }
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
}

#[test]
fn a_token_the_keyring_wont_take_is_kept_in_memory() {
    let fake = Fake::default();
    fake.broken(true);
    let stored = Stored::new(&fake);

    stored.set("a", "r1").expect("memory takes it");
    assert_eq!(stored.get("a").unwrap().as_deref(), Some("r1"));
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
fn nothing_stored_is_signed_out_and_an_unreadable_keyring_is_an_error() {
    let fake = Fake::default();
    let stored = Stored::new(&fake);
    assert_eq!(stored.get("a"), Ok(None));
    fake.broken(true);
    assert!(stored.get("a").is_err());
}

#[test]
fn discarding_clears_memory_and_keyring() {
    let fake = Fake::default();
    let stored = Stored::new(&fake);
    stored.set("a", "r1").unwrap();
    fake.broken(true);
    stored.set("a", "r2").unwrap();
    fake.broken(false);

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
}

#[test]
fn a_shut_vault_leaves_it_in_memory_as_before() {
    let fake = Fake::default();
    fake.broken(true);
    let stored = Stored::new(&fake);

    stored.set("a", "r1").unwrap();

    assert_eq!(
        stored.memory().get("a").map(|m| m.secret.as_str()),
        Some("r1")
    );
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

// Clear text in an older version's config file (`clear_text` moves it out)

use crate::engine::config::{AccountCapabilities, AuthBackend, FileAccountConfig, HistorySync};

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
    fake.unreadable_vault();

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

/// Wherever it was, a save that fails leaves the credential as it was.
#[test]
fn a_failed_save_puts_back_exactly_what_was_stored() {
    let failed = |stored: &Stored<&Fake>, key: &str| {
        store_for(stored, key, "new", || Err::<(), _>("disk full".to_string())).unwrap_err();
    };
    let fake = Fake::default();
    fake.open_vault();
    let stored = Stored::new(&fake);
    stored.set("a", "in-keyring").unwrap();
    fake.broken(true);
    stored.set("b", "in-vault").unwrap();
    fake.broken(false);

    for key in ["a", "b", "none"] {
        failed(&stored, key);
    }
    let restarted = Stored::new(&fake);
    assert_eq!(restarted.get("a").unwrap().as_deref(), Some("in-keyring"));
    assert_eq!(fake.in_vault("b").as_deref(), Some("in-vault"));
    assert_eq!(restarted.get("none"), Ok(None));

    // No keyring: only memory.
    let bare = Fake::default();
    bare.broken(true);
    let stored = Stored::new(&bare);
    stored.set("a", "old").unwrap();
    failed(&stored, "a");
    assert_eq!(stored.get("a").unwrap().as_deref(), Some("old"));
}

/// Another copy of the app may be moving or replacing it: nothing is stored.
#[test]
fn a_credential_that_cant_be_locked_isnt_stored() {
    let not_a_dir = std::env::temp_dir().join(format!("nlm-lock-{}", std::process::id()));
    std::fs::write(&not_a_dir, "").expect("file");
    let fake = Fake {
        lock_dir: Some(not_a_dir.clone()),
        ..Fake::default()
    };
    let stored = Stored::new(&fake);

    store_for(&stored, "a", "new", || Ok(())).expect_err("not locked");

    assert_eq!(stored.get("a"), Ok(None));
    let _ = std::fs::remove_file(not_a_dir);
}

/// Ours is in memory from an outage, and another process has stored `theirs`
/// since (`None`: nobody has, so the keyring still has the one ours replaced).
fn after_an_outage<'a>(fake: &'a Fake, theirs: Option<&str>) -> Stored<&'a Fake> {
    let ours = Stored::new(fake);
    ours.set("a", "r1").unwrap();
    fake.broken(true);
    ours.set("a", "r2").unwrap();
    fake.broken(false);
    if let Some(theirs) = theirs {
        Stored::new(fake).set("a", theirs).unwrap();
    }
    ours
}

#[test]
fn a_renewal_never_replaces_what_another_process_stored() {
    let fake = Fake::default();
    let ours = after_an_outage(&fake, Some("theirs"));
    assert_eq!(ours.rotate("a", "r2", "r3"), Ok(false));
    assert_eq!(fake.keyring.lock().unwrap()["a"], "theirs");
    assert_eq!(ours.get("a"), Ok(None), "asks to sign in");

    // Known to be newer than what's stored: it goes there.
    let fake = Fake::default();
    let ours = after_an_outage(&fake, None);
    assert_eq!(ours.rotate("a", "r2", "r3"), Ok(true));
    assert_eq!(fake.keyring.lock().unwrap()["a"], "r3");
    assert!(ours.memory().is_empty());

    // Can't be read: nothing says what it holds, so memory only.
    let fake = Fake::default();
    let ours = after_an_outage(&fake, None);
    fake.broken(true);
    assert_eq!(ours.rotate("a", "r2", "r3"), Ok(true));
    fake.broken(false);
    assert_eq!(fake.keyring.lock().unwrap()["a"], "r1");
    assert_eq!(ours.get("a").unwrap().as_deref(), Some("r3"));
    assert_eq!(ours.rotate("a", "r3", "r4"), Ok(true));
    assert_eq!(fake.keyring.lock().unwrap()["a"], "r4");
}

#[test]
fn a_refusal_never_discards_what_another_process_stored() {
    let fake = Fake::default();
    let ours = after_an_outage(&fake, Some("theirs"));
    ours.discard_refused("a", "r2").unwrap();
    assert_eq!(fake.keyring.lock().unwrap()["a"], "theirs");
    assert_eq!(ours.get("a").unwrap().as_deref(), Some("theirs"));

    let fake = Fake::default();
    let ours = after_an_outage(&fake, None);
    ours.discard_refused("a", "r2").unwrap();
    assert_eq!(ours.get("a"), Ok(None), "nor is the older one tried");
    assert_eq!(Stored::new(&fake).get("a"), Ok(None));
}

/// Started during the outage, so it never knew what was stored.
#[test]
fn a_secret_from_before_anything_was_read_isnt_taken_for_newer() {
    let fake = Fake::default();
    Stored::new(&fake).set("a", "stored").unwrap();
    fake.broken(true);
    let ours = Stored::new(&fake);
    ours.set("a", "r2").unwrap();
    fake.broken(false);
    assert_eq!(ours.rotate("a", "r2", "r3"), Ok(false));
    assert_eq!(fake.keyring.lock().unwrap()["a"], "stored");

    // Nothing stored: nobody's to replace.
    let fake = Fake::default();
    fake.broken(true);
    let ours = Stored::new(&fake);
    ours.set("a", "r2").unwrap();
    fake.broken(false);
    assert_eq!(ours.rotate("a", "r2", "r3"), Ok(true));
    assert_eq!(fake.keyring.lock().unwrap()["a"], "r3");
}
