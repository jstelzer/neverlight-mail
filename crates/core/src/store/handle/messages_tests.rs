use crate::models::AttachmentData;
use crate::store::test_support::{email, folder, ACCOUNT};
use crate::store::CacheHandle;

async fn cache() -> CacheHandle {
    let cache = CacheHandle::open_in_memory().expect("open cache");
    cache
        .save_folders(ACCOUNT.into(), vec![folder("inbox", Some("inbox"))])
        .await
        .expect("save folders");
    cache
}

async fn listed(cache: &CacheHandle) -> Vec<String> {
    cache
        .load_threads(ACCOUNT.into(), "inbox".into(), None, 50)
        .await
        .expect("load threads")
        .threads
        .into_iter()
        .map(|t| t.latest.email_id)
        .collect()
}

#[tokio::test]
async fn saved_messages_are_listed_and_a_removed_one_is_not() {
    let cache = cache().await;
    cache
        .save_messages(
            ACCOUNT.into(),
            "inbox".into(),
            vec![
                email("e1", "t1", &["inbox"], 100),
                email("e2", "t2", &["inbox"], 200),
            ],
        )
        .await
        .expect("save");
    assert_eq!(listed(&cache).await, ["e2", "e1"]);

    cache
        .remove_message(ACCOUNT.into(), "e2".into())
        .await
        .expect("remove");
    assert_eq!(listed(&cache).await, ["e1"]);
}

#[tokio::test]
async fn a_delta_batch_removes_saves_and_sets_state() {
    let cache = cache().await;
    cache
        .save_messages(
            ACCOUNT.into(),
            "inbox".into(),
            vec![email("gone", "t1", &["inbox"], 100)],
        )
        .await
        .expect("save");
    cache
        .delta_email_batch(
            ACCOUNT.into(),
            vec!["gone".into()],
            vec![("inbox".into(), vec![email("new", "t2", &["inbox"], 200)])],
            "Email".into(),
            "e9".into(),
        )
        .await
        .expect("delta");
    assert_eq!(listed(&cache).await, ["new"]);
    let state = cache
        .get_state(ACCOUNT.into(), "Email".into())
        .await
        .expect("state");
    assert_eq!(state.as_deref(), Some("e9"));
}

#[tokio::test]
async fn a_saved_body_loads_back_with_its_attachments() {
    let cache = cache().await;
    cache
        .save_messages(
            ACCOUNT.into(),
            "inbox".into(),
            vec![email("e1", "t1", &["inbox"], 100)],
        )
        .await
        .expect("save");
    assert_eq!(
        cache
            .load_body(ACCOUNT.into(), "e1".into())
            .await
            .expect("load"),
        None
    );

    let attachment = AttachmentData {
        filename: "notes.txt".into(),
        mime_type: "text/plain".into(),
        data: b"hello".to_vec(),
    };
    cache
        .save_body(
            ACCOUNT.into(),
            "e1".into(),
            "**hi**".into(),
            "hi".into(),
            vec![attachment.clone()],
        )
        .await
        .expect("save body");
    let (markdown, plain, attachments) = cache
        .load_body(ACCOUNT.into(), "e1".into())
        .await
        .expect("load")
        .expect("cached");
    assert_eq!((markdown.as_str(), plain.as_str()), ("**hi**", "hi"));
    assert_eq!(attachments, [attachment]);
}

#[tokio::test]
async fn search_finds_a_saved_message_by_subject() {
    let cache = cache().await;
    let mut wanted = email("e1", "t1", &["inbox"], 100);
    wanted.subject = "Quarterly invoice".into();
    cache
        .save_messages(
            ACCOUNT.into(),
            "inbox".into(),
            vec![wanted, email("e2", "t2", &["inbox"], 200)],
        )
        .await
        .expect("save");
    let found = cache
        .search(ACCOUNT.into(), "invoice".into())
        .await
        .expect("search");
    let ids: Vec<&str> = found.iter().map(|m| m.email_id.as_str()).collect();
    assert_eq!(ids, ["e1"]);
}
