//! Moving out to a vault, on a host with no keyring.

use super::*;

/// Whether or not it could be written, nothing is stored over it or cleared:
/// having no keyring says nothing about what the vault holds.
#[test]
fn an_unreadable_vault_isnt_an_empty_one_without_a_keyring() {
    for writes in [true, false] {
        let dir = old_config(&format!("vault-{writes}"), vec![password("a", "secret-1")]);
        let (keyring, tokens) = (Fake::default(), Fake::default());
        keyring.broken(true);
        keyring
            .no_keyring
            .store(true, std::sync::atomic::Ordering::SeqCst);
        keyring.open_vault();
        Stored::new(&keyring).set(&key("a"), "newer").unwrap();
        keyring.vault_reads(false);
        keyring.vault_writes(writes);
        let passwords = Stored::new(&keyring);
        let refresh = Stored::new(&tokens);

        move_out_of(&dir, &passwords, &refresh).expect_err("unread");
        assert!(text(&dir).contains("secret-1"));
        assert!(passwords.get(&key("a")).is_err(), "not the file's");
        assert_eq!(keyring.in_vault(&key("a")).as_deref(), Some("newer"));

        keyring.vault_reads(true);
        move_out_of(&dir, &passwords, &refresh).expect("moved");
        assert!(!text(&dir).contains("secret-"));
        assert_eq!(passwords.get(&key("a")).unwrap().as_deref(), Some("newer"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// An open vault that's empty but can't be written: it may take it later, so
/// the file keeps it.
#[test]
fn a_vault_that_wont_take_it_leaves_the_file_for_later() {
    let dir = old_config("vault-full", vec![password("a", "secret-1")]);
    let (keyring, tokens) = (Fake::default(), Fake::default());
    keyring.broken(true);
    keyring
        .no_keyring
        .store(true, std::sync::atomic::Ordering::SeqCst);
    keyring.open_vault();
    keyring.vault_writes(false);
    let passwords = Stored::new(&keyring);
    let refresh = Stored::new(&tokens);
    move_out_of(&dir, &passwords, &refresh).expect_err("not taken");
    assert!(text(&dir).contains("secret-1"));
    let stored = passwords.get(&key("a")).unwrap();
    assert_eq!(stored.as_deref(), Some("secret-1"), "usable meanwhile");

    keyring.vault_writes(true);
    move_out_of(&dir, &passwords, &refresh).expect("moved");
    assert_eq!(keyring.in_vault(&key("a")).as_deref(), Some("secret-1"));
    let _ = std::fs::remove_dir_all(&dir);
}
