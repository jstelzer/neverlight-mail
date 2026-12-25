//! One keyring and vault shared by two processes, each with its own memory.

use super::*;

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

/// Refused before the keyring is back: neither the refused one nor the one it
/// had replaced is used once it is, but a later sign-in is.
#[test]
fn a_refusal_during_an_outage_lasts() {
    for theirs in [None, Some("theirs")] {
        let fake = Fake::default();
        let ours = after_an_outage(&fake, None);
        fake.broken(true);
        ours.discard_refused("a", "r2").unwrap_err();
        assert!(ours.get("a").is_err(), "it may hold a good one");
        fake.broken(false);
        if let Some(theirs) = theirs {
            Stored::new(&fake).set("a", theirs).unwrap();
        }

        assert_eq!(ours.get("a").unwrap().as_deref(), theirs);
        ours.finish_discard("a").unwrap();
        let restarted = Stored::new(&fake);
        assert_eq!(restarted.get("a").unwrap().as_deref(), theirs);
        ours.set("a", "signed in").unwrap();
        assert_eq!(ours.get("a").unwrap().as_deref(), Some("signed in"));
    }
}

/// With no keyring, the vault is where a newer one would be.
#[test]
fn an_unreadable_vault_is_neither_written_nor_deleted_from() {
    let fake = Fake::default();
    fake.broken(true);
    fake.no_keyring
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let changes: [fn(&Stored<&Fake>); 2] = [
        |ours| assert_eq!(ours.rotate("a", "r2", "r3"), Ok(true)),
        |ours| ours.discard_refused("a", "r2").unwrap_err().clear(),
    ];
    for change in changes {
        *fake.vault.lock().unwrap() = None;
        let ours = Stored::new(&fake);
        ours.set("a", "r2").unwrap();
        fake.open_vault();
        Stored::new(&fake).set("a", "theirs").unwrap();
        fake.vault_reads(false);
        change(&ours);
        fake.vault_reads(true);
        assert_eq!(fake.in_vault("a").as_deref(), Some("theirs"));
    }
}

/// The older one in the keyring was seen before the lock, so it's known to be
/// replaced by the vault's: refusing that one doesn't bring it back.
#[test]
fn a_refused_vault_secret_doesnt_uncover_the_one_it_replaced() {
    for theirs in [None, Some("theirs")] {
        let fake = Fake::default();
        fake.open_vault();
        let ours = Stored::new(&fake);
        ours.set("a", "r0").unwrap();
        ours.get("a").unwrap();
        fake.broken(true);
        ours.set("a", "r1").unwrap();
        assert_eq!(fake.in_vault("a").as_deref(), Some("r1"));

        ours.discard_refused("a", "r1").unwrap_err();
        assert_eq!(fake.in_vault("a"), None);
        fake.broken(false);
        if let Some(theirs) = theirs {
            Stored::new(VaultShut(&fake)).set("a", theirs).unwrap();
        }

        assert_eq!(ours.get("a").unwrap().as_deref(), theirs);
        ours.finish_discard("a").unwrap();
        assert_eq!(Stored::new(&fake).get("a").unwrap().as_deref(), theirs);
    }
}

/// A process whose user skipped the vault.
pub(crate) struct VaultShut<'a>(pub(crate) &'a Fake);

impl Backing for VaultShut<'_> {
    fn saved_grant(&self, key: &str) -> Result<Option<IssuedTo>, String> {
        self.0.saved_grant(key)
    }
    fn keyring_get(&self, key: &str) -> Result<Option<String>, String> {
        self.0.keyring_get(key)
    }
    fn keyring_set(&self, key: &str, secret: &str) -> Result<(), String> {
        self.0.keyring_set(key, secret)
    }
    fn keyring_delete(&self, key: &str) -> Result<(), String> {
        self.0.keyring_delete(key)
    }
    fn vault_get(&self, _: &str) -> Result<Option<String>, VaultError> {
        Err(VaultError::Shut)
    }
    fn vault_set(&self, _: &str, _: &str) -> Result<(), VaultError> {
        Err(VaultError::Shut)
    }
    fn vault_delete(&self, _: &str) -> Result<(), VaultError> {
        Ok(())
    }
}

/// Ours is in the vault from an outage. Another process, with the vault shut,
/// signed in since: that's in the keyring, and ours neither replaces it when
/// renewed nor takes it along when refused, before the recovery or after.
#[test]
fn a_sign_in_past_a_shut_vault_stays() {
    let setup = |fake: &Fake| {
        fake.open_vault();
        fake.broken(true);
        Stored::new(fake).set("a", "r1").unwrap();
    };
    let sign_in = |fake: &Fake| {
        fake.broken(false);
        Stored::new(VaultShut(fake)).set("a", "theirs").unwrap();
    };
    let in_keyring = |fake: &Fake| fake.keyring.lock().unwrap().get("a").cloned();

    let fake = Fake::default();
    setup(&fake);
    sign_in(&fake);
    let ours = Stored::new(&fake);
    assert_eq!(ours.rotate("a", "r1", "r2"), Ok(true));
    assert_eq!(in_keyring(&fake).as_deref(), Some("theirs"));
    assert_eq!(
        fake.in_vault("a").as_deref(),
        Some("r2"),
        "goes on with its own"
    );
    assert_eq!(ours.get("a").unwrap().as_deref(), Some("r2"));

    ours.discard_refused("a", "r2").unwrap();
    assert_eq!(in_keyring(&fake).as_deref(), Some("theirs"));
    assert_eq!(fake.in_vault("a"), None);
    assert_eq!(ours.get("a").unwrap().as_deref(), Some("theirs"));

    let fake = Fake::default();
    setup(&fake);
    let ours = Stored::new(&fake);
    ours.discard_refused("a", "r1").unwrap_err();
    sign_in(&fake);
    ours.finish_discard("a").unwrap();
    assert_eq!(in_keyring(&fake).as_deref(), Some("theirs"));
}

/// The keyring locks between sending its token and the refusal.
#[test]
fn a_refusal_the_keyring_cant_confirm_is_remembered() {
    for theirs in [None, Some("theirs")] {
        let fake = Fake::default();
        Stored::new(&fake).set("a", "r1").unwrap();
        let ours = Stored::new(&fake);
        assert_eq!(ours.get("a").unwrap().as_deref(), Some("r1"));
        fake.broken(true);
        ours.discard_refused("a", "r1").unwrap_err();
        fake.broken(false);
        if let Some(theirs) = theirs {
            Stored::new(&fake).set("a", theirs).unwrap();
        }
        assert_eq!(ours.get("a").unwrap().as_deref(), theirs);
        ours.finish_discard("a").unwrap();
        assert_eq!(Stored::new(&fake).get("a").unwrap().as_deref(), theirs);
    }
}
