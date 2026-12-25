//! Old clear-text credentials leave a real config file, against a fake
//! keyring and vault.

use std::path::PathBuf;

use super::*;
use crate::engine::config::{AccountCapabilities, HistorySync};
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
    std::fs::remove_dir(&blocked).expect("unblock");

    let next = Stored::new(&keyring);
    move_out_of(&dir, &next, &Stored::new(&tokens)).expect("moved");

    assert!(!text(&dir).contains("secret-"));
    assert_eq!(next.get(&key("b")).unwrap().as_deref(), Some("secret-2"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn without_a_keyring_memory_has_it_and_the_file_doesnt() {
    let accounts = vec![password("a", "secret-1"), password("b", "secret-2")];
    let dir = old_config("memory", accounts);
    let (keyring, tokens) = (Fake::default(), Fake::default());
    keyring.broken(true);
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

    // Account b got another one: not cleared before it's stored.
    write(&dir, accounts());
    let at = dir.clone();
    keyring.when_stored(&key("b"), move || {
        write(
            &at,
            vec![password("a", "secret-1"), password("b", "secret-3")],
        );
    });
    move_out_of(&dir, &passwords, &Stored::new(&tokens)).expect_err("still one in clear");
    assert!(text(&dir).contains("secret-3"));
    let _ = std::fs::remove_dir_all(&dir);
}
