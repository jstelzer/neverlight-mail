use crate::engine::drafts::DraftId;
use crate::engine::store::CacheHandle;
use crate::engine::store::test_support::{ACCOUNT, folder};

fn temp_dir() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("nm-handle-{}", DraftId::new().as_str()))
}

#[tokio::test]
async fn opening_creates_both_databases_and_data_survives_a_reopen() {
    let dir = temp_dir();
    {
        let cache = CacheHandle::open_in(&dir, "t").expect("open");
        cache
            .save_folders(ACCOUNT.into(), vec![folder("inbox", Some("inbox"))])
            .await
            .expect("save");
    }
    for file in ["cache-t.db", "drafts-t.db"] {
        assert!(dir.join(file).exists(), "{file} missing");
    }

    let cache = CacheHandle::open_in(&dir, "t").expect("reopen");
    let folders = cache.load_folders(ACCOUNT.into()).await.expect("load");
    assert_eq!(folders.len(), 1);
    drop(cache);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn clones_share_one_cache_across_tasks() {
    let cache = CacheHandle::open_in_memory().expect("open");
    let writer = cache.clone();
    tokio::spawn(async move {
        writer
            .save_folders(ACCOUNT.into(), vec![folder("inbox", Some("inbox"))])
            .await
            .expect("save")
    })
    .await
    .expect("task");
    let folders = cache.load_folders(ACCOUNT.into()).await.expect("load");
    assert_eq!(folders.len(), 1);
}
