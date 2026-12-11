use crate::store::flags_to_u8;
use crate::store::test_support::{email, folder, ACCOUNT};
use crate::store::CacheHandle;

/// A cache holding `e1` in inbox, read and not starred on the server.
async fn cache() -> CacheHandle {
    let cache = CacheHandle::open_in_memory().expect("open cache");
    cache
        .save_folders(ACCOUNT.into(), vec![folder("inbox", Some("inbox"))])
        .await
        .expect("save folders");
    cache
        .save_messages(
            ACCOUNT.into(),
            "inbox".into(),
            vec![email("e1", "t1", &["inbox"], 100)],
        )
        .await
        .expect("save");
    cache
}

/// `e1`'s (is_read, is_starred) as the list shows it.
async fn flags(cache: &CacheHandle) -> (bool, bool) {
    let m = cache
        .load_conversation(ACCOUNT.into(), "t1".into(), "inbox".into())
        .await
        .expect("load")
        .pop()
        .expect("e1");
    (m.is_read, m.is_starred)
}

async fn star_locally(cache: &CacheHandle) {
    cache
        .update_flags(
            ACCOUNT.into(),
            "e1".into(),
            flags_to_u8(true, true),
            "star".into(),
        )
        .await
        .expect("update");
}

#[tokio::test]
async fn a_local_change_shows_until_reverted() {
    let cache = cache().await;
    star_locally(&cache).await;
    assert_eq!(flags(&cache).await, (true, true));
    cache
        .revert_pending_op(ACCOUNT.into(), "e1".into())
        .await
        .expect("revert");
    assert_eq!(flags(&cache).await, (true, false));
}

#[tokio::test]
async fn a_confirmed_change_becomes_the_server_flags() {
    let cache = cache().await;
    star_locally(&cache).await;
    cache
        .clear_pending_op(ACCOUNT.into(), "e1".into(), flags_to_u8(true, true))
        .await
        .expect("clear");
    assert_eq!(flags(&cache).await, (true, true));
    // Nothing pending is left to expire.
    let expired = cache
        .expire_pending_ops(ACCOUNT.into(), -60)
        .await
        .expect("expire");
    assert_eq!(expired, 0);
}

#[tokio::test]
async fn a_pending_change_past_its_age_expires_to_the_server_flags() {
    let cache = cache().await;
    star_locally(&cache).await;
    // Younger than an hour: kept.
    assert_eq!(
        cache
            .expire_pending_ops(ACCOUNT.into(), 3600)
            .await
            .expect("expire"),
        0
    );
    // A negative age puts every pending op past it.
    assert_eq!(
        cache
            .expire_pending_ops(ACCOUNT.into(), -60)
            .await
            .expect("expire"),
        1
    );
    assert_eq!(flags(&cache).await, (true, false));
}
