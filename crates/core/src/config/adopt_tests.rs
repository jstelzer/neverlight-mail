//! The TUI's move to a config of its own (#377), over scratch directories
//! and credentials in memory.

use std::fs;

use super::*;
use crate::engine::config::home::take_tui_files;
use crate::engine::config::{AccountCapabilities, HistorySync};
use crate::engine::vault::{Vault, VaultError};
use crate::test_secrets::Memory;

const URL: &str = "https://mail.example/jmap/session";

struct Host {
    root: PathBuf,
    places: Places,
    shared_passwords: Memory,
    shared_tokens: Memory,
    passwords: Memory,
    tokens: Memory,
}

impl Host {
    /// A shared config with an app-password account (`pw`) and an OAuth one
    /// (`oauth`), their credentials in the shared keyring, and the databases
    /// of the apps that have run.
    fn with(name: &str, apps: &[&str]) -> Self {
        let root = std::env::temp_dir().join(format!("nlm-adopt-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let places = Places {
            shared: root.join("shared"),
            own: root.join("own"),
            databases: root.join("data"),
        };
        for dir in [&places.shared, &places.own, &places.databases] {
            fs::create_dir_all(dir).unwrap();
        }
        for app in apps {
            fs::write(places.databases.join(format!("cache-{app}.db")), "").unwrap();
        }
        let config = MultiAccountFileConfig {
            accounts: vec![
                account("pw", AuthBackend::Keyring),
                account("oauth", oauth()),
            ],
        };
        config.create_in(&places.shared).unwrap();
        Self {
            root,
            places,
            shared_passwords: Memory::holding(&password_key("pw", URL), "app-password"),
            shared_tokens: Memory::holding("oauth", "refresh"),
            passwords: Memory::holding("unrelated", "x"),
            tokens: Memory::holding("unrelated", "x"),
        }
    }

    fn adopt(&self) -> Result<Adopted, String> {
        adopt(
            &self.places,
            &Credentials {
                shared_passwords: &self.shared_passwords,
                shared_tokens: &self.shared_tokens,
                passwords: &self.passwords,
                tokens: &self.tokens,
            },
        )
    }

    fn password(&self) -> Option<String> {
        self.passwords.stored(&password_key("pw", URL))
    }

    fn shared_config(&self) -> String {
        fs::read_to_string(self.places.shared.join(CONFIG_FILE)).unwrap()
    }

    fn own_ids(&self) -> Vec<String> {
        MultiAccountFileConfig::read(&self.places.own.join(CONFIG_FILE))
            .unwrap()
            .expect("the TUI's config is written")
            .accounts
            .into_iter()
            .map(|a| a.id)
            .collect()
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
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

fn oauth() -> AuthBackend {
    AuthBackend::OAuth {
        issuer: "https://mail.example".into(),
        client_id: "client".into(),
        resource: URL.into(),
        token_endpoint: "https://mail.example/token".into(),
        scope: None,
        refresh_token_plaintext: None,
        tokens_carry_grant: false,
    }
}

#[test]
fn next_to_a_desktop_app_the_refresh_token_stays_the_desktops() {
    for desktop in ["cosmic", "neverlight-mail"] {
        let host = Host::with(&format!("desktop-{desktop}"), &[desktop, "tui"]);
        let before = host.shared_config();

        assert_eq!(host.adopt(), Ok(Adopted::Accounts(2)));

        assert_eq!(host.own_ids(), ["pw", "oauth"], "the same IDs");
        assert_eq!(host.password().as_deref(), Some("app-password"));
        assert_eq!(host.tokens.stored("oauth"), None, "asks for a sign-in");
        assert_eq!(
            host.shared_tokens.stored("oauth").as_deref(),
            Some("refresh")
        );
        assert_eq!(host.shared_config(), before);
    }
}

#[test]
fn with_no_desktop_app_the_refresh_token_moves() {
    let host = Host::with("headless", &["tui"]);
    assert_eq!(host.adopt(), Ok(Adopted::Accounts(2)));
    assert_eq!(host.tokens.stored("oauth").as_deref(), Some("refresh"));
    assert_eq!(
        host.shared_tokens.stored("oauth"),
        None,
        "never in two places"
    );
    assert_eq!(host.password().as_deref(), Some("app-password"));
}

#[test]
fn a_new_tui_next_to_a_desktop_app_starts_empty() {
    let host = Host::with("new", &["cosmic"]);
    assert_eq!(host.adopt(), Ok(Adopted::Nothing));
    assert!(host.own_ids().is_empty());
    assert_eq!(host.password(), None);
    // And stays so, now that it has run.
    fs::write(host.places.databases.join("cache-tui.db"), "").unwrap();
    assert_eq!(host.adopt(), Ok(Adopted::Already));
    assert!(host.own_ids().is_empty());
}

#[test]
fn an_account_removed_later_in_either_app_stays_the_others() {
    let host = Host::with("removed", &["cosmic", "tui"]);
    host.adopt().unwrap();
    let remove = |dir: &Path, id: &str| {
        MultiAccountFileConfig::update_in(dir, |c| c.remove(id).ok_or("gone".into())).unwrap();
    };
    remove(&host.places.shared, "pw");
    assert_eq!(host.own_ids(), ["pw", "oauth"]);
    remove(&host.places.own, "oauth");
    assert_eq!(host.adopt(), Ok(Adopted::Already));
    assert_eq!(host.own_ids(), ["pw"], "not copied again");
    assert!(host.shared_config().contains("oauth"));
}

#[test]
fn a_token_the_tui_already_has_is_newer() {
    let mut host = Host::with("newer", &["tui"]);
    host.tokens = Memory::holding("oauth", "from the vault");
    host.adopt().unwrap();
    assert_eq!(
        host.tokens.stored("oauth").as_deref(),
        Some("from the vault")
    );
}

#[test]
fn a_config_that_cant_be_read_isnt_an_empty_one() {
    let host = Host::with("garbled", &["cosmic", "tui"]);
    fs::write(host.places.shared.join(CONFIG_FILE), "not json").unwrap();
    assert!(host.adopt().is_err());
    assert!(!host.places.own.join(CONFIG_FILE).exists(), "tries again");
}

#[test]
fn clear_text_credentials_of_an_old_version_reach_neither_file() {
    let host = Host::with("clear", &["tui"]);
    let mut token = oauth();
    let AuthBackend::OAuth {
        refresh_token_plaintext,
        ..
    } = &mut token
    else {
        unreachable!()
    };
    *refresh_token_plaintext = Some("clear-refresh".into());
    let password = AuthBackend::Plaintext {
        value: "clear-password".into(),
    };
    let old = MultiAccountFileConfig {
        accounts: vec![account("pw", password), account("oauth", token)],
    };
    let old = serde_json::to_string(&old).unwrap();
    fs::write(host.places.shared.join(CONFIG_FILE), old).unwrap();
    host.shared_passwords.tokens.lock().unwrap().clear();
    host.shared_tokens.tokens.lock().unwrap().clear();

    assert_eq!(host.adopt(), Ok(Adopted::Accounts(2)));

    assert_eq!(host.password().as_deref(), Some("clear-password"));
    assert_eq!(
        host.tokens.stored("oauth").as_deref(),
        Some("clear-refresh")
    );
    let own = fs::read_to_string(host.places.own.join(CONFIG_FILE)).unwrap();
    for file in [own, host.shared_config()] {
        assert!(!file.contains("clear-"), "{file}");
    }
}

#[test]
fn the_vault_moves_and_the_choices_are_copied() {
    let host = Host::with("vault", &["cosmic", "tui"]);
    let passphrase = || "a long enough passphrase".to_string().into();
    let old = Vault::at(host.places.shared.clone());
    let new = Vault::at(host.places.own.clone());
    fs::write(host.places.shared.join("tui.json"), "{}").unwrap();
    old.create(passphrase()).unwrap();
    old.set("oauth-refresh:oauth", "refresh").unwrap();

    let refused = take_tui_files(&Vault::at(host.places.shared.clone()), &new);
    assert!(
        refused.is_err_and(|e| e.contains(&VaultError::InUse.to_string())),
        "an older TUI has it open"
    );
    drop(old);

    let old = Vault::at(host.places.shared.clone());
    take_tui_files(&old, &new).unwrap();
    assert!(!old.exists());
    new.open(passphrase()).unwrap();
    let token = new.get("oauth-refresh:oauth").unwrap();
    assert_eq!(token.as_deref(), Some("refresh"));
    assert!(host.places.own.join("tui.json").exists());

    // Again, as at every start: nothing left to do.
    take_tui_files(&old, &new).unwrap();
}

#[test]
fn a_vault_half_moved_is_finished() {
    let host = Host::with("half", &["tui"]);
    let passphrase = || "a long enough passphrase".to_string().into();
    let old = Vault::at(host.places.shared.clone());
    old.create(passphrase()).unwrap();
    old.set("k", "v").unwrap();
    drop(old);
    let (from, to) = (&host.places.shared, &host.places.own);
    fs::rename(from.join("vault.age"), to.join("vault.age")).unwrap();

    let new = Vault::at(to.clone());
    take_tui_files(&Vault::at(from.clone()), &new).unwrap();
    new.open(passphrase()).unwrap();
    assert_eq!(new.get("k").unwrap().as_deref(), Some("v"));
}
