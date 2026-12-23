//! Overlapping changes to the config file (#378). Two updates in one process
//! open the lock file separately, so they exclude each other as two
//! processes do.

use std::sync::mpsc;
use std::thread;

use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nlm-update-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn account(id: &str) -> FileAccountConfig {
    FileAccountConfig {
        id: id.into(),
        label: id.into(),
        jmap_url: "https://mail.example/jmap/session".into(),
        username: id.into(),
        auth: AuthBackend::Keyring,
        email_addresses: Vec::new(),
        capabilities: AccountCapabilities::default(),
        history_sync: HistorySync::Off,
        server_identity: None,
    }
}

fn add(dir: &Path, id: &str) {
    MultiAccountFileConfig::update_in(dir, |multi| {
        multi.accounts.push(account(id));
        Ok(())
    })
    .unwrap();
}

fn saved(dir: &Path) -> Vec<FileAccountConfig> {
    MultiAccountFileConfig::read(&dir.join(CONFIG_FILE))
        .unwrap()
        .unwrap_or_default()
        .accounts
}

#[test]
fn an_account_removed_during_another_change_stays_removed() {
    let dir = scratch("removed");
    add(&dir, "a");
    add(&dir, "b");
    let (has_read, wait) = mpsc::channel();

    thread::scope(|s| {
        // An app connecting to b: it has read the file and not saved yet.
        s.spawn(|| {
            MultiAccountFileConfig::update_in(&dir, |multi| {
                has_read.send(()).unwrap();
                thread::sleep(Duration::from_millis(200));
                multi.account_mut("b")?.capabilities.supports_push = true;
                Ok(())
            })
            .unwrap();
        });
        wait.recv().unwrap();
        MultiAccountFileConfig::update_in(&dir, |multi| multi.remove("a").ok_or("no a".into()))
            .unwrap();
    });

    let left = saved(&dir);
    assert_eq!(left.iter().map(|a| &a.id).collect::<Vec<_>>(), ["b"]);
    assert!(
        left[0].capabilities.supports_push,
        "the other change is kept too"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn accounts_added_at_once_are_all_kept() {
    let dir = scratch("added");
    thread::scope(|s| {
        for t in 0..8 {
            let dir = &dir;
            s.spawn(move || (0..5).for_each(|n| add(dir, &format!("{t}-{n}"))));
        }
    });
    assert_eq!(saved(&dir).len(), 40);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_change_that_fails_or_changes_nothing_writes_nothing() {
    let dir = scratch("nothing");
    let file = dir.join(CONFIG_FILE);
    MultiAccountFileConfig::update_in(&dir, |_| Ok(())).unwrap();
    assert!(!file.exists(), "no file is made for no accounts");

    let failed = MultiAccountFileConfig::update_in(&dir, |multi| {
        multi.accounts.push(account("a"));
        Err::<(), _>("changed my mind".into())
    });
    assert_eq!(failed, Err("changed my mind".into()));
    assert!(!file.exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_secret_in_clear_text_is_never_written() {
    let dir = scratch("clear");
    let refused = MultiAccountFileConfig::update_in(&dir, |multi| {
        let value = "hunter2".into();
        multi.accounts.push(FileAccountConfig {
            auth: AuthBackend::Plaintext { value },
            ..account("a")
        });
        Ok(())
    });
    assert!(refused.is_err());
    assert!(!dir.join(CONFIG_FILE).exists());
    let _ = fs::remove_dir_all(&dir);
}
