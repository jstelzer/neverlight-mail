//! Old clear-text credentials leave a real config file, against a fake
//! keyring and vault.

use std::path::PathBuf;

use super::*;
use crate::engine::config::{AccountCapabilities, HistorySync};
use crate::engine::secrets::store_for;
use crate::engine::secrets::tests::Fake;

const URL: &str = "https://mail.example/jmap/session";

fn password(id: &str, secret: &str) -> FileAccountConfig {
    account(
        id,
        AuthBackend::Plaintext {
            value: secret.into(),
        },
    )
}

fn browser(id: &str, secret: Option<&str>) -> FileAccountConfig {
    account(
        id,
        AuthBackend::OAuth {
            issuer: "https://mail.example".into(),
            client_id: "c".into(),
            resource: URL.into(),
            token_endpoint: "https://mail.example/token".into(),
            scope: None,
            refresh_token_plaintext: secret.map(Into::into),
            tokens_carry_grant: false,
        },
    )
}

fn account(id: &str, auth: AuthBackend) -> FileAccountConfig {
    FileAccountConfig {
        id: id.into(),
        label: id.into(),
        jmap_url: URL.into(),
        username: id.into(),
        auth,
        email_addresses: Vec::new(),
        capabilities: AccountCapabilities::default(),
        history_sync: HistorySync::Off,
        server_identity: None,
    }
}

fn key(id: &str) -> String {
    password_key(id, URL)
}

/// An older version's file: written as is, which `update` would refuse.
fn old_config(name: &str, accounts: Vec<FileAccountConfig>) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nlm-clear-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    write(&dir, accounts);
    dir
}

fn write(dir: &Path, accounts: Vec<FileAccountConfig>) {
    let json = serde_json::to_string(&MultiAccountFileConfig { accounts }).expect("json");
    std::fs::write(dir.join("config.json"), json).expect("write");
}

fn text(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("config.json")).expect("read")
}

#[test]
fn every_credential_leaves_the_file_together() {
    let cases = [
        vec![password("a", "secret-1"), password("b", "secret-2")],
        vec![
            browser("a", Some("secret-1")),
            browser("b", Some("secret-2")),
        ],
        vec![password("a", "secret-1"), browser("b", Some("secret-2"))],
    ];
    for (n, accounts) in cases.into_iter().enumerate() {
        let dir = old_config(&format!("together-{n}"), accounts);
        let (keyring, tokens) = (Fake::default(), Fake::default());
        let (passwords, tokens) = (Stored::new(&keyring), Stored::new(&tokens));

        move_out_of(&dir, &passwords, &tokens).expect("moved");

        assert!(!text(&dir).contains("secret-"), "case {n}: {}", text(&dir));
        let config = MultiAccountFileConfig::load_in(&dir).expect("read");
        for (account, secret) in config.expect("config").accounts.iter().zip(["1", "2"]) {
            let held = match account.auth {
                AuthBackend::OAuth { .. } => tokens.get(&account.id),
                _ => passwords.get(&key(&account.id)),
            };
            assert_eq!(held.unwrap(), Some(format!("secret-{secret}")), "case {n}");
        }
        // Other changes work again.
        MultiAccountFileConfig::update_in(&dir, |c| Ok(c.remove("a"))).expect("saved");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_newer_stored_credential_wins_and_the_old_one_still_leaves() {
    let accounts = vec![
        password("a", "secret-old"),
        browser("b", Some("secret-old")),
    ];
    let dir = old_config("newer", accounts);
    let (keyring, vault) = (Fake::default(), Fake::default());
    vault.open_vault();
    vault.broken(true);
    let (passwords, tokens) = (Stored::new(&keyring), Stored::new(&vault));
    passwords.set(&key("a"), "new").unwrap();
    tokens.set("b", "new").unwrap();
    assert_eq!(vault.in_vault("b").as_deref(), Some("new"));

    move_out_of(&dir, &passwords, &tokens).expect("moved");

    assert!(!text(&dir).contains("secret-"));
    assert_eq!(passwords.get(&key("a")).unwrap().as_deref(), Some("new"));
    assert_eq!(tokens.get("b").unwrap().as_deref(), Some("new"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The file couldn't be written, and the app restarted.
#[test]
fn the_next_run_finishes_what_one_couldnt() {
    let accounts = vec![password("a", "secret-1"), password("b", "secret-2")];
    let dir = old_config("again", accounts);
    let (keyring, tokens) = (Fake::default(), Fake::default());
    // Stored, but then the file can't be written: a directory is where the
    // write's temp file goes.
    let blocked = dir.join("config.tmp");
    std::fs::create_dir(&blocked).expect("block");
    let first = Stored::new(&keyring);
    move_out_of(&dir, &first, &Stored::new(&tokens)).expect_err("not written");
    assert_eq!(first.get(&key("a")).unwrap().as_deref(), Some("secret-1"));
    assert!(text(&dir).contains("secret-1"));
    let restarted = Stored::new(&keyring);
    assert_eq!(restarted.get(&key("a")), Ok(None), "kept for that run only");
    std::fs::remove_dir(&blocked).expect("unblock");

    let next = Stored::new(&keyring);
    move_out_of(&dir, &next, &Stored::new(&tokens)).expect("moved");

    assert!(!text(&dir).contains("secret-"));
    assert_eq!(next.get(&key("b")).unwrap().as_deref(), Some("secret-2"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same, but tried again before any restart: what the first try let this
/// run use isn't a newer credential, so it's stored before the file is cleared.
#[test]
fn a_retry_in_the_same_run_stores_what_it_clears() {
    let accounts = vec![password("a", "secret-1"), browser("b", Some("secret-2"))];
    let dir = old_config("retry", accounts);
    let (keyring, tokens) = (Fake::default(), Fake::default());
    let (passwords, refresh) = (Stored::new(&keyring), Stored::new(&tokens));
    let blocked = dir.join("config.tmp");
    std::fs::create_dir(&blocked).expect("block");
    for _ in 0..2 {
        move_out_of(&dir, &passwords, &refresh).expect_err("not written");
        assert_eq!(refresh.get("b").unwrap().as_deref(), Some("secret-2"));
    }
    std::fs::remove_dir(&blocked).expect("unblock");

    move_out_of(&dir, &passwords, &refresh).expect("moved");

    assert!(!text(&dir).contains("secret-"));
    let restarted = (Stored::new(&keyring), Stored::new(&tokens));
    assert_eq!(
        restarted.0.get(&key("a")).unwrap().as_deref(),
        Some("secret-1")
    );
    assert_eq!(restarted.1.get("b").unwrap().as_deref(), Some("secret-2"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A renewal while the keyring was away left its token in memory only: it's
/// stored before the file's older one is cleared, or nothing is cleared.
#[test]
fn a_newer_credential_in_memory_is_stored_before_the_file_is_cleared() {
    let dir = old_config("renewed", vec![browser("a", Some("secret-old"))]);
    let (keyring, tokens) = (Fake::default(), Fake::default());
    let (passwords, refresh) = (Stored::new(&keyring), Stored::new(&tokens));
    let blocked = dir.join("config.tmp");
    std::fs::create_dir(&blocked).expect("block");
    move_out_of(&dir, &passwords, &refresh).expect_err("not written");
    std::fs::remove_dir(&blocked).expect("unblock");
    tokens.broken(true);
    refresh.set("a", "renewed").unwrap();

    move_out_of(&dir, &passwords, &refresh).expect_err("nowhere to keep it");
    assert!(text(&dir).contains("secret-old"));
    assert_eq!(refresh.get("a").unwrap().as_deref(), Some("renewed"));

    tokens.broken(false);
    move_out_of(&dir, &passwords, &refresh).expect("moved");
    assert!(!text(&dir).contains("secret-"));
    let restarted = Stored::new(&tokens);
    assert_eq!(restarted.get("a").unwrap().as_deref(), Some("renewed"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// This process has a password only in memory; another stored a different one
/// since. Nothing says which is newer: the stored one is kept, and this run
/// asks for a sign-in rather than use either.
#[test]
fn a_later_sign_in_elsewhere_isnt_overwritten() {
    let dir = old_config("conflict", vec![password("a", "secret-old")]);
    let (keyring, tokens) = (Fake::default(), Fake::default());
    let (ours, theirs) = (Stored::new(&keyring), Stored::new(&keyring));
    let refresh = Stored::new(&tokens);
    keyring.broken(true);
    ours.set(&key("a"), "ours").unwrap();
    keyring.broken(false);
    theirs.set(&key("a"), "theirs").unwrap();

    move_out_of(&dir, &ours, &refresh).expect("moved");

    assert!(!text(&dir).contains("secret-"));
    let restarted = Stored::new(&keyring);
    let stored = |s: &Stored<&Fake>| s.get(&key("a")).unwrap();
    assert_eq!(stored(&restarted).as_deref(), Some("theirs"));
    assert_eq!(stored(&ours), None, "asks to sign in");

    // A save that fails still leaves it asking; one that works ends it.
    store_for(&ours, &key("a"), "new", || Err::<(), _>("disk full".into())).unwrap_err();
    assert_eq!(stored(&ours), None);
    assert_eq!(stored(&restarted).as_deref(), Some("theirs"));
    ours.set(&key("a"), "new").unwrap();
    assert_eq!(stored(&ours).as_deref(), Some("new"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same, but the file can't be written at first, and the stored one is
/// discarded before the retry: that doesn't make the file's one good again.
#[test]
fn a_retry_after_a_conflict_doesnt_bring_the_file_copy_back() {
    let dir = old_config("conflict-retry", vec![browser("a", Some("secret-old"))]);
    let (keyring, tokens) = (Fake::default(), Fake::default());
    let (ours, theirs) = (Stored::new(&tokens), Stored::new(&tokens));
    let passwords = Stored::new(&keyring);
    tokens.broken(true);
    ours.set("a", "ours").unwrap();
    tokens.broken(false);
    theirs.set("a", "theirs").unwrap();
    let blocked = dir.join("config.tmp");
    std::fs::create_dir(&blocked).expect("block");
    move_out_of(&dir, &passwords, &ours).expect_err("not written");
    assert_eq!(ours.get("a"), Ok(None));
    theirs.discard("a").unwrap();
    std::fs::remove_dir(&blocked).expect("unblock");

    move_out_of(&dir, &passwords, &ours).expect("moved");

    assert!(!text(&dir).contains("secret-"));
    assert_eq!(ours.get("a"), Ok(None), "still asks to sign in");
    assert_eq!(Stored::new(&tokens).get("a"), Ok(None));
    let _ = std::fs::remove_dir_all(&dir);
}

/// No keyring when the file was cleared, so only memory has its secret. One
/// that turns up later may hold a newer one.
#[test]
fn a_keyring_that_turns_up_beats_what_came_from_the_file() {
    let dir = old_config("turns-up", vec![password("a", "secret-old")]);
    let (keyring, tokens) = (Fake::default(), Fake::default());
    Stored::new(&keyring).set(&key("a"), "newer").unwrap();
    keyring.broken(true);
    let gone = |gone| {
        keyring
            .no_keyring
            .store(gone, std::sync::atomic::Ordering::SeqCst)
    };
    gone(true);
    let passwords = Stored::new(&keyring);
    let refresh = Stored::new(&tokens);
    move_out_of(&dir, &passwords, &refresh).expect("moved");
    let stored = || passwords.get(&key("a")).unwrap();
    assert_eq!(stored().as_deref(), Some("secret-old"));
    move_out_of(&dir, &passwords, &refresh).expect("nothing left");
    assert_eq!(stored().as_deref(), Some("secret-old"), "the only copy");

    gone(false);
    keyring.broken(false);
    assert_eq!(stored().as_deref(), Some("newer"));
    Stored::new(&keyring).discard(&key("a")).unwrap();
    assert_eq!(stored(), None, "the old one stays replaced");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Once it has left the file, by this process or another, the file's copy is
/// no credential: one discarded since doesn't come back as it.
#[test]
fn a_cleared_credential_doesnt_come_back() {
    for moved_by_another in [false, true] {
        let dir = old_config(
            &format!("back-{moved_by_another}"),
            vec![browser("a", Some("secret-old"))],
        );
        let (keyring, tokens) = (Fake::default(), Fake::default());
        let (passwords, refresh) = (Stored::new(&keyring), Stored::new(&tokens));
        let another = Stored::new(&tokens);
        let blocked = dir.join("config.tmp");
        std::fs::create_dir(&blocked).expect("block");
        move_out_of(&dir, &passwords, &refresh).expect_err("not written");
        std::fs::remove_dir(&blocked).expect("unblock");
        another.set("a", "newer").unwrap();

        let mover = if moved_by_another { &another } else { &refresh };
        move_out_of(&dir, &passwords, mover).expect("moved");
        another.discard("a").unwrap();

        assert_eq!(refresh.get("a"), Ok(None), "by another: {moved_by_another}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn without_a_keyring_memory_has_it_and_the_file_doesnt() {
    let accounts = vec![password("a", "secret-1"), password("b", "secret-2")];
    let dir = old_config("memory", accounts);
    let (keyring, tokens) = (Fake::default(), Fake::default());
    keyring.broken(true);
    keyring
        .no_keyring
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let passwords = Stored::new(&keyring);

    move_out_of(&dir, &passwords, &Stored::new(&tokens)).expect("moved");

    assert!(!text(&dir).contains("secret-"));
    assert_eq!(
        passwords.get(&key("b")).unwrap().as_deref(),
        Some("secret-2")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// It may hold a newer credential: nothing is stored over it or cleared.
#[test]
fn an_unreadable_vault_leaves_the_file_for_later() {
    let dir = old_config("vault", vec![password("a", "secret-1")]);
    let (keyring, tokens) = (Fake::default(), Fake::default());
    keyring.open_vault();
    keyring.unreadable_vault();

    move_out_of(&dir, &Stored::new(&keyring), &Stored::new(&tokens)).expect_err("unread");

    assert!(text(&dir).contains("secret-1"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Another app changes the file while the keyring is asked.
#[test]
fn a_change_meanwhile_is_neither_lost_nor_undone() {
    let accounts = || vec![password("a", "secret-1"), password("b", "secret-2")];
    let (keyring, tokens) = (Fake::default(), Fake::default());

    // Account b was removed: it and its credential stay gone.
    let dir = old_config("removed", accounts());
    let at = dir.clone();
    keyring.when_stored(&key("b"), move || {
        write(&at, vec![password("a", "secret-1")])
    });
    let passwords = Stored::new(&keyring);
    move_out_of(&dir, &passwords, &Stored::new(&tokens)).expect("moved");
    assert!(!text(&dir).contains("secret-"));
    assert!(!text(&dir).contains("\"b\""), "not written back");
    assert_eq!(passwords.get(&key("b")), Ok(None));
    assert!(passwords.get(&key("a")).unwrap().is_some());

    let _ = std::fs::remove_dir_all(&dir);
}

/// It may hold a newer one, which would lose to the old one in memory.
#[test]
fn a_locked_keyring_leaves_the_file_for_later() {
    let dir = old_config("locked", vec![browser("a", Some("secret-old"))]);
    let (keyring, tokens) = (Fake::default(), Fake::default());
    Stored::new(&tokens).set("a", "newer").unwrap();
    tokens.broken(true);
    let (passwords, refresh) = (Stored::new(&keyring), Stored::new(&tokens));

    move_out_of(&dir, &passwords, &refresh).expect_err("locked");
    assert!(text(&dir).contains("secret-old"));
    tokens.broken(false);
    assert_eq!(refresh.get("a").unwrap().as_deref(), Some("newer"));

    move_out_of(&dir, &passwords, &refresh).expect("moved");
    assert!(!text(&dir).contains("secret-"));
    assert_eq!(refresh.get("a").unwrap().as_deref(), Some("newer"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The file has another password by the time the first one is stored: the
/// one that ends up stored is the file's.
#[test]
fn a_credential_edited_meanwhile_is_the_one_kept() {
    let accounts = |b| vec![password("a", "secret-1"), password("b", b)];
    let dir = old_config("edited", accounts("secret-2"));
    let (keyring, tokens) = (Fake::default(), Fake::default());
    let at = dir.clone();
    keyring.when_stored(&key("b"), move || write(&at, accounts("secret-3")));

    move_out_of(&dir, &Stored::new(&keyring), &Stored::new(&tokens)).expect("moved");

    assert!(!text(&dir).contains("secret-"));
    let restarted = Stored::new(&keyring);
    assert_eq!(
        restarted.get(&key("b")).unwrap().as_deref(),
        Some("secret-3")
    );
    assert_eq!(
        restarted.get(&key("a")).unwrap().as_deref(),
        Some("secret-1")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Another process signs in between the look and the store: it waits, and
/// its token is the one that stays.
#[test]
fn a_sign_in_during_the_move_wins() {
    let dir = old_config("signin", vec![browser("a", Some("secret-old"))]);
    let keyring = Fake::default();
    let mut fake = Fake::default();
    fake.lock_dir = Some(dir.clone());
    let tokens: &'static Fake = Box::leak(Box::new(fake));
    let (signed_in, done) = std::sync::mpsc::channel();
    tokens.when_stored("a", move || {
        std::thread::spawn(move || {
            let elsewhere = Stored::new(tokens);
            let stored = store_for(&elsewhere, "a", "signed-in", || Ok(()));
            signed_in.send(stored).expect("sent");
        });
        std::thread::sleep(std::time::Duration::from_millis(50));
    });

    let refresh = Stored::new(tokens);
    move_out_of(&dir, &Stored::new(&keyring), &refresh).expect("moved");
    done.recv().expect("ran").expect("stored");

    assert!(!text(&dir).contains("secret-"));
    assert_eq!(refresh.get("a").unwrap().as_deref(), Some("signed-in"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[path = "clear_text_vault_tests.rs"]
mod vault;
