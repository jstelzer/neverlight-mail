use super::*;
use crate::engine::models::CoverageEnd;
use crate::engine::store::test_support::{ACCOUNT, email, save_head, setup_conn};

#[test]
fn conversation_is_oldest_first_and_spans_mailboxes() {
    let conn = setup_conn();
    save_head(
        &conn,
        "inbox",
        vec![
            email("e1", "t1", &["inbox"], 100),
            email("e2", "t1", &["sent"], 200),
            email("e3", "t1", &["inbox"], 300),
            email("e4", "t1", &["trash"], 400),
        ],
        Some(("e1", 100)),
        CoverageEnd::Reached,
    );

    let ids_of =
        |v: Vec<MessageSummary>| -> Vec<String> { v.into_iter().map(|m| m.email_id).collect() };
    let from_inbox = do_load_conversation(&conn, ACCOUNT, "t1", "inbox").expect("inbox");
    assert_eq!(ids_of(from_inbox), vec!["e1", "e2", "e3"]);

    let from_trash = do_load_conversation(&conn, ACCOUNT, "t1", "trash").expect("trash");
    assert_eq!(ids_of(from_trash), vec!["e1", "e2", "e3", "e4"]);
}

#[test]
fn saving_conversation_removes_emails_the_server_dropped() {
    let conn = setup_conn();
    save_head(
        &conn,
        "inbox",
        vec![
            email("e1", "t1", &["inbox"], 100),
            email("ghost", "t1", &["inbox"], 150),
            email("x1", "t2", &["inbox"], 120),
        ],
        Some(("e1", 100)),
        CoverageEnd::Reached,
    );

    let server = vec![
        email("e1", "t1", &["inbox"], 100),
        email("e2", "t1", &["sent"], 200),
    ];
    do_save_conversation(
        &conn,
        ACCOUNT,
        "t1",
        &server,
        &StateBase::current(&conn, ACCOUNT, "Email"),
    )
    .expect("save");

    let conversation = do_load_conversation(&conn, ACCOUNT, "t1", "inbox").expect("load");
    let ids: Vec<&str> = conversation.iter().map(|m| m.email_id.as_str()).collect();
    assert_eq!(ids, vec!["e1", "e2"]);

    // Other threads are untouched.
    let other = do_load_conversation(&conn, ACCOUNT, "t2", "inbox").expect("load t2");
    assert_eq!(other.len(), 1);
}

#[test]
fn empty_server_thread_clears_the_conversation() {
    let conn = setup_conn();
    save_head(
        &conn,
        "inbox",
        vec![email("e1", "t1", &["inbox"], 100)],
        Some(("e1", 100)),
        CoverageEnd::Reached,
    );
    do_save_conversation(
        &conn,
        ACCOUNT,
        "t1",
        &[],
        &StateBase::current(&conn, ACCOUNT, "Email"),
    )
    .expect("save");
    assert!(
        do_load_conversation(&conn, ACCOUNT, "t1", "inbox")
            .expect("load")
            .is_empty()
    );
    assert!(
        super::super::do_load_threads(&conn, ACCOUNT, "inbox", None, 50)
            .expect("load threads")
            .threads
            .is_empty()
    );
}
