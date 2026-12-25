use super::*;
use crate::engine::config::{AccountCapabilities, HistorySync};
use crate::engine::models::Folder;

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

/// The entry went, then the app quit or the cache failed.
#[tokio::test]
async fn the_next_start_cleans_what_a_removal_couldnt() {
    let dir = std::env::temp_dir().join(format!("nlm-removal-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let config = MultiAccountFileConfig {
        accounts: vec![account("a"), account("b")],
    };
    config.create_in(&dir).expect("config");
    let cache = CacheHandle::open_in_memory().expect("cache");
    for id in ["a", "b"] {
        let inbox = Folder {
            name: "Inbox".into(),
            path: "Inbox".into(),
            role: Some("inbox".into()),
            sort_order: 0,
            unread_count: 0,
            total_count: 0,
            parent_id: None,
            mailbox_id: format!("inbox-{id}"),
            rights: Default::default(),
        };
        cache
            .save_folders(id.into(), vec![inbox])
            .await
            .expect("save");
    }

    // The config can't be written: nothing was removed.
    fs::create_dir(dir.join("config.tmp")).expect("block");
    remove_entry(&dir, "b").unwrap_err();
    fs::remove_dir(dir.join("config.tmp")).expect("unblock");
    remove_entry(&dir, "a").expect("removed");

    finish_removals_in(&dir, &cache).await;

    assert!(
        cache
            .load_folders("a".into())
            .await
            .expect("load")
            .is_empty()
    );
    assert_eq!(cache.load_folders("b".into()).await.expect("load").len(), 1);
    assert!(!dir.join(FILE).exists(), "nothing left to do");
    let _ = fs::remove_dir_all(&dir);
}
