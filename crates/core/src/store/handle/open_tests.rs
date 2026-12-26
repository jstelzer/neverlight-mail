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
        // As a cache from before the contacts step: its tables gone, and
        // the version its position, so it and every later step run again.
        let conn = rusqlite::Connection::open(dir.join("cache-t.db")).expect("db");
        conn.execute_batch("DROP TABLE contact_addresses; DROP TABLE contact_books;")
            .expect("undo the contacts step");
        let contacts = STEPS.iter().position(|(name, _)| *name == "contacts");
        conn.pragma_update(None, "user_version", contacts.expect("the contacts step"))
            .expect("version");
        drop(conn);
        open_twice_at_once(&dir);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn migrating_the_drafts_database_twice_at_once_works() {
    use crate::engine::store::schema::attach_drafts;
    // Only the drafts database is shared: each connection has its own
    // in-memory cache, so nothing else keeps the two apart.
    for _ in 0..50 {
        let dir = temp_dir();
        std::fs::create_dir_all(&dir).expect("dir");
        let drafts = dir.join("drafts-t.db").to_string_lossy().into_owned();
        let start = std::sync::Arc::new(std::sync::Barrier::new(2));
        let opens: Vec<_> = (0..2)
            .map(|_| {
                let (drafts, start) = (drafts.clone(), start.clone());
                std::thread::spawn(move || {
                    let mut conn = rusqlite::Connection::open_in_memory().expect("open");
                    conn.execute_batch("PRAGMA busy_timeout = 5000;")
                        .expect("timeout");
                    start.wait();
                    attach_drafts(&mut conn, &drafts)
                })
            })
            .collect();
        for open in opens {
            open.join()
                .expect("thread")
                .expect("attach and migrate drafts");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_cache_that_cant_take_a_step_is_set_aside() {
    use crate::engine::store::schema::STEPS;
    let dir = temp_dir();
    drop(CacheHandle::open_in(&dir, "t").expect("open"));
    // A damaged schema: the folders table gone, the version before the step
    // that adds a column to it.
    let rights = STEPS
        .iter()
        .position(|(name, _)| *name == "folders.rights")
        .expect("the folders.rights step");
    let conn = rusqlite::Connection::open(dir.join("cache-t.db")).expect("db");
    conn.execute_batch("DROP TABLE folders").expect("drop");
    conn.pragma_update(None, "user_version", rights)
        .expect("version");
    drop(conn);

    let cache = CacheHandle::open_in(&dir, "t").expect("reopen, fresh");
    drop(cache);
    let aside = std::fs::read_dir(&dir)
        .expect("dir")
        .filter_map(|e| e.ok())
        .any(|e| e.file_name().to_string_lossy().contains(".broken-"));
    assert!(aside, "the damaged cache is set aside");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn unsorted_mail_survives_reopening_until_a_run_covered_it() {
    use crate::engine::store::{BatchCreated, BatchSaved, StateBase};
    let dir = temp_dir();
    async fn last(cache: &CacheHandle, since: &str, state: &str) -> BatchSaved {
        cache
            .delta_email_batch(
                ACCOUNT.into(),
                vec!["gone".into()],
                vec![],
                StateBase(Some(since.into())),
                state.into(),
                BatchCreated::Last(vec![]),
            )
            .await
            .expect("last page")
    }
    {
        let cache = CacheHandle::open_in(&dir, "t").expect("open");
        cache
            .delta_email_batch(
                ACCOUNT.into(),
                vec![],
                vec![],
                StateBase(None),
                "e1".into(),
                BatchCreated::More(vec!["keep".into(), "gone".into()]),
            )
            .await
            .expect("first page");
    }
    {
        let cache = CacheHandle::open_in(&dir, "t").expect("reopen");
        assert!(matches!(
            last(&cache, "stale", "e2").await,
            BatchSaved::Stale
        ));
        let BatchSaved::Written(ids) = last(&cache, "e1", "e2").await else {
            panic!("stale last page");
        };
        assert_eq!(ids, ["keep"]);
    }
    // #388: handed to a run that never finished, in an app that quit.
    let cache = CacheHandle::open_in(&dir, "t").expect("reopen again");
    let BatchSaved::Written(ids) = last(&cache, "e2", "e3").await else {
        panic!("stale next sync");
    };
    assert_eq!(ids, ["keep"], "not sorted yet");
    cache
        .sorted_new(ACCOUNT.into(), vec!["keep".into()])
        .await
        .expect("sorted");
    let BatchSaved::Written(ids) = last(&cache, "e3", "e4").await else {
        panic!("stale sync after");
    };
    assert!(ids.is_empty(), "sorted once");
    drop(cache);
    let _ = std::fs::remove_dir_all(&dir);
}
