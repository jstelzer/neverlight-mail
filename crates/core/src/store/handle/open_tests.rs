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

/// Open the cache in `dir` from two threads at once (#197), and fail if
/// either open failed or set the cache aside.
fn open_twice_at_once(dir: &std::path::Path) {
    let start = std::sync::Arc::new(std::sync::Barrier::new(2));
    let opens: Vec<_> = (0..2)
        .map(|_| {
            let (dir, start) = (dir.to_path_buf(), start.clone());
            std::thread::spawn(move || {
                start.wait();
                CacheHandle::open_in(&dir, "t").map(drop)
            })
        })
        .collect();
    for open in opens {
        open.join().expect("thread").expect("open");
    }
    let aside: Vec<_> = std::fs::read_dir(dir)
        .expect("dir")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".broken-"))
        .collect();
    assert!(aside.is_empty(), "set aside: {aside:?}");
}

#[test]
fn opening_a_new_cache_twice_at_once_sets_nothing_aside() {
    for _ in 0..20 {
        let dir = temp_dir();
        open_twice_at_once(&dir);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn migrating_a_cache_twice_at_once_sets_nothing_aside() {
    use crate::engine::store::schema::STEPS;
    for _ in 0..20 {
        let dir = temp_dir();
        drop(CacheHandle::open_in(&dir, "t").expect("open"));
        // One step behind: as a cache from before the last step.
        let conn = rusqlite::Connection::open(dir.join("cache-t.db")).expect("db");
        conn.execute_batch("DROP TABLE contact_addresses; DROP TABLE contact_books;")
            .expect("undo the last step");
        conn.pragma_update(None, "user_version", STEPS.len() - 1)
            .expect("version");
        drop(conn);
        open_twice_at_once(&dir);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
