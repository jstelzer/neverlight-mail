use crate::engine::store::test_support::{ACCOUNT, folder};
use crate::engine::store::{CacheHandle, Saved, StateBase};

fn cache() -> CacheHandle {
    CacheHandle::open_in_memory().expect("open cache")
}

async fn mailbox_ids(cache: &CacheHandle) -> Vec<String> {
    let mut ids: Vec<String> = cache
        .load_folders(ACCOUNT.into())
        .await
        .expect("load folders")
        .into_iter()
        .map(|f| f.mailbox_id)
        .collect();
    ids.sort();
    ids
}

#[tokio::test]
async fn saved_folders_load_back() {
    let cache = cache();
    cache
        .save_folders(
            ACCOUNT.into(),
            vec![folder("inbox", Some("inbox")), folder("sent", Some("sent"))],
        )
        .await
        .expect("save");
    assert_eq!(mailbox_ids(&cache).await, ["inbox", "sent"]);
}

#[tokio::test]
async fn upsert_keeps_other_folders_and_remove_drops_only_the_named() {
    let cache = cache();
    cache
        .save_folders(ACCOUNT.into(), vec![folder("inbox", Some("inbox"))])
        .await
        .expect("save");
    cache
        .upsert_folders(ACCOUNT.into(), vec![folder("archive", Some("archive"))])
        .await
        .expect("upsert");
    assert_eq!(mailbox_ids(&cache).await, ["archive", "inbox"]);

    cache
        .remove_folders(ACCOUNT.into(), vec!["inbox".into()])
        .await
        .expect("remove");
    assert_eq!(mailbox_ids(&cache).await, ["archive"]);
}

#[tokio::test]
async fn sync_state_is_set_directly_and_by_the_folder_batches() {
    let cache = cache();
    let state = |resource: &str| cache.get_state(ACCOUNT.into(), resource.into());
    assert_eq!(state("Email").await.expect("get"), None);

    cache
        .set_state(ACCOUNT.into(), "Email".into(), "e1".into())
        .await
        .expect("set");
    assert_eq!(state("Email").await.expect("get").as_deref(), Some("e1"));

    cache
        .save_folders_and_set_state(
            ACCOUNT.into(),
            vec![folder("inbox", Some("inbox"))],
            StateBase(None),
            "m1".into(),
        )
        .await
        .expect("save and set");
    assert_eq!(state("Mailbox").await.expect("get").as_deref(), Some("m1"));

    // Saved on an older state (#271): nothing written.
    let saved = cache
        .save_folders_and_set_state(
            ACCOUNT.into(),
            vec![folder("sent", Some("sent"))],
            StateBase(None),
            "m0".into(),
        )
        .await
        .expect("stale save");
    assert_eq!(saved, Saved::Stale);
    assert_eq!(mailbox_ids(&cache).await, ["inbox"]);
    assert_eq!(state("Mailbox").await.expect("get").as_deref(), Some("m1"));
}

#[tokio::test]
async fn removing_an_account_clears_its_folders_and_state() {
    let cache = cache();
    cache
        .save_folders_and_set_state(
            ACCOUNT.into(),
            vec![folder("inbox", Some("inbox"))],
            StateBase(None),
            "m1".into(),
        )
        .await
        .expect("save");
    cache.remove_account(ACCOUNT.into()).await.expect("remove");
    assert!(mailbox_ids(&cache).await.is_empty());
    assert_eq!(
        cache
            .get_state(ACCOUNT.into(), "Mailbox".into())
            .await
            .expect("get"),
        None
    );
}
