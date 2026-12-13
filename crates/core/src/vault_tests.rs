//! The vault against a directory of its own. Each `create` and `open`
//! runs scrypt (about a second), so the tests make few.

use std::path::{Path, PathBuf};

use super::*;

const SECRET: &str = "refresh-token-in-the-vault";

fn temp_dir() -> PathBuf {
    std::env::temp_dir().join(format!(
        "nm-vault-{}",
        crate::drafts::DraftId::new().as_str()
    ))
}

fn pass(p: &str) -> SecretString {
    SecretString::from(p.to_string())
}

/// Every byte the vault wrote, to check none of it is the secret.
fn written(dir: &Path) -> Vec<u8> {
    let mut all = std::fs::read(dir.join("vault.key")).unwrap();
    all.extend(std::fs::read(dir.join("vault.age")).unwrap());
    all
}

#[test]
fn a_vault_keeps_secrets_across_runs_under_its_passphrase_only() {
    let dir = temp_dir();
    let vault = Vault::at(dir.clone());
    assert!(!vault.exists());
    vault.create(pass("correct horse")).unwrap();
    vault.set("oauth-refresh:a", SECRET).unwrap();
    vault
        .set("me@https://mail.example", "app-password")
        .unwrap();
    vault.delete("me@https://mail.example").unwrap();

    // Nothing in clear on disk, the secret or the vault's key.
    let bytes = written(&dir);
    assert!(
        !bytes.windows(SECRET.len()).any(|w| w == SECRET.as_bytes()),
        "the secret is on disk in clear"
    );
    assert!(
        !bytes.windows(14).any(|w| w == b"AGE-SECRET-KEY"),
        "the key is in clear"
    );
    #[cfg(unix)]
    for file in ["vault.key", "vault.age"] {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join(file))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "{file}");
    }

    // The next run: shut until opened, and only by the passphrase.
    drop(vault);
    let next = Vault::at(dir.clone());
    assert!(next.exists());
    assert_eq!(next.get("oauth-refresh:a"), Err(VaultError::Shut));
    assert_eq!(next.set("x", "y"), Err(VaultError::Shut));
    assert_eq!(next.delete("x"), Ok(()), "nothing reachable to delete");
    let before = written(&dir);
    assert_eq!(next.open(pass("wrong")), Err(VaultError::WrongPassphrase));
    assert_eq!(written(&dir), before, "a wrong passphrase changes nothing");
    next.open(pass("correct horse")).unwrap();
    assert_eq!(
        next.get("oauth-refresh:a").unwrap().as_deref(),
        Some(SECRET)
    );
    assert_eq!(next.get("me@https://mail.example"), Ok(None), "deleted");

    assert_eq!(
        next.create(pass("again, but long enough")),
        Err(VaultError::Exists)
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn opening_where_there_is_no_vault_says_so() {
    let vault = Vault::at(temp_dir());
    assert_eq!(vault.open(pass("any")), Err(VaultError::Missing));
}

/// One process at a time (#151): a second one sharing the vault would
/// share its refresh tokens, and race their rotation. It's refused before
/// any passphrase is tried, and gets the vault once the first is done.
#[test]
fn a_second_process_is_refused_while_the_first_has_it() {
    let dir = temp_dir();
    let one = Vault::at(dir.clone());
    one.create(pass("pass phrase pp")).unwrap();
    one.set("oauth-refresh:a", "r1").unwrap();

    let two = Vault::at(dir.clone());
    assert_eq!(two.open(pass("pass phrase pp")), Err(VaultError::InUse));
    assert_eq!(two.open(pass("wrong")), Err(VaultError::InUse));
    assert_eq!(two.get("oauth-refresh:a"), Err(VaultError::Shut));

    drop(one);
    two.open(pass("pass phrase pp")).unwrap();
    assert_eq!(two.get("oauth-refresh:a").unwrap().as_deref(), Some("r1"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A new vault needs a long enough passphrase, checked before anything is
/// written or scrypt runs; characters, not bytes.
#[test]
fn a_new_vault_refuses_a_short_passphrase() {
    let dir = temp_dir();
    let vault = Vault::at(dir.clone());
    for short in ["", "a", "elevenchars", "ééééééééééé"] {
        assert_eq!(
            vault.create(pass(short)),
            Err(VaultError::TooShort),
            "{short:?}"
        );
    }
    assert!(!vault.exists(), "nothing written");
    assert!(check_passphrase("twelve chars").is_ok());
    assert!(
        check_passphrase("éééééééééééé").is_ok(),
        "12 characters, 24 bytes"
    );
}
