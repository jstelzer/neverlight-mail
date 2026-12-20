use super::*;
use crate::engine::drafts::Draft;
use crate::engine::store::drafts::do_save_draft;
use crate::engine::store::schema::migrated_in_memory;

fn conn_with(ids: &[&str]) -> Connection {
    let conn = migrated_in_memory();
    for id in ids {
        do_save_draft(
            &conn,
            &Draft {
                id: DraftId((*id).into()),
                account_id: "a".into(),
                from: "me@example.com".into(),
                to: "you@example.com".into(),
                cc: String::new(),
                bcc: String::new(),
                subject: format!("subject {id}"),
                body: "body".into(),
                in_reply_to: None,
                references: None,
                responds_to: None,
            },
        )
        .expect("save draft");
    }
    conn
}

fn id(s: &str) -> DraftId {
    DraftId(s.into())
}

fn state(conn: &Connection, s: &str) -> Option<SendState> {
    do_list(conn, "a")
        .expect("list")
        .into_iter()
        .find(|item| item.id.as_str() == s)
        .map(|item| item.state)
}

#[test]
fn a_draft_is_not_in_the_outbox_until_queued() {
    let conn = conn_with(&["d1"]);
    assert!(do_list(&conn, "a").expect("list").is_empty());
    assert!(do_queue(&conn, &id("d1"), 100).expect("queue"));
    assert_eq!(
        state(&conn, "d1"),
        Some(SendState::Queued {
            attempts: 0,
            next_attempt_at: 100,
            last_error: None
        })
    );
    assert!(!do_queue(&conn, &id("missing"), 100).expect("queue"));
}

#[test]
fn only_one_claim_wins() {
    let conn = conn_with(&["d1"]);
    do_queue(&conn, &id("d1"), 100).expect("queue");
    assert!(!do_claim(&conn, &id("d1"), 99, 0).expect("not due yet"));
    assert!(do_claim(&conn, &id("d1"), 100, 0).expect("claim"));
    assert!(!do_claim(&conn, &id("d1"), 101, 0).expect("claimed already"));
    assert_eq!(state(&conn, "d1"), Some(SendState::Sending { since: 100 }));
    // Queueing again can't steal it from the sender either.
    assert!(!do_queue(&conn, &id("d1"), 102).expect("queue"));
}

#[test]
fn a_stale_claim_is_due_and_can_be_claimed_again() {
    let conn = conn_with(&["d1"]);
    do_queue(&conn, &id("d1"), 100).expect("queue");
    do_claim(&conn, &id("d1"), 100, 0).expect("claim");
    assert!(do_due(&conn, "a", 200, 100).expect("due").is_empty());
    assert_eq!(do_due(&conn, "a", 200, 101).expect("due"), vec![id("d1")]);
    assert!(do_claim(&conn, &id("d1"), 200, 101).expect("reclaim"));
}

#[test]
fn due_lists_only_due_messages_oldest_first() {
    let conn = conn_with(&["d1", "d2", "d3"]);
    do_queue(&conn, &id("d2"), 50).expect("queue");
    do_queue(&conn, &id("d1"), 60).expect("queue");
    do_queue(&conn, &id("d3"), 500).expect("queue");
    assert_eq!(
        do_due(&conn, "a", 100, 0).expect("due"),
        vec![id("d2"), id("d1")]
    );
    assert!(do_due(&conn, "other", 100, 0).expect("due").is_empty());
}

#[test]
fn requeue_counts_the_attempt_and_keeps_the_error() {
    let conn = conn_with(&["d1"]);
    do_queue(&conn, &id("d1"), 100).expect("queue");
    do_claim(&conn, &id("d1"), 100, 0).expect("claim");
    do_requeue(&conn, &id("d1"), 100, 130, "offline").expect("requeue");
    assert_eq!(
        state(&conn, "d1"),
        Some(SendState::Queued {
            attempts: 1,
            next_attempt_at: 130,
            last_error: Some("offline".into())
        })
    );
    do_claim(&conn, &id("d1"), 130, 0).expect("claim");
    do_fail(&conn, &id("d1"), 130, "refused").expect("fail");
    assert_eq!(
        state(&conn, "d1"),
        Some(SendState::Failed {
            attempts: 2,
            error: "refused".into()
        })
    );
    assert!(do_due(&conn, "a", i64::MAX, 0).expect("due").is_empty());
    // A retry queues it afresh.
    assert!(do_queue(&conn, &id("d1"), 200).expect("retry"));
    assert_eq!(
        state(&conn, "d1"),
        Some(SendState::Queued {
            attempts: 0,
            next_attempt_at: 200,
            last_error: None
        })
    );
}

#[test]
fn unqueue_makes_a_draft_again_but_not_while_sending() {
    let conn = conn_with(&["d1", "d2"]);
    assert_eq!(
        do_unqueue(&conn, &id("d1")).expect("unqueue"),
        Unqueued::NotQueued
    );
    do_queue(&conn, &id("d1"), 100).expect("queue");
    assert_eq!(
        do_unqueue(&conn, &id("d1")).expect("unqueue"),
        Unqueued::Done
    );
    assert_eq!(state(&conn, "d1"), None);

    do_queue(&conn, &id("d2"), 100).expect("queue");
    do_claim(&conn, &id("d2"), 100, 0).expect("claim");
    assert_eq!(
        do_unqueue(&conn, &id("d2")).expect("unqueue"),
        Unqueued::Sending
    );
    assert_eq!(state(&conn, "d2"), Some(SendState::Sending { since: 100 }));
}

#[test]
fn a_claim_taken_over_is_neither_renewed_nor_recorded() {
    // #258: claimed at 100, taken over at 900 (100 had expired by then).
    let conn = conn_with(&["d1"]);
    do_queue(&conn, &id("d1"), 100).expect("queue");
    do_claim(&conn, &id("d1"), 100, 0).expect("claim");
    assert!(do_claim(&conn, &id("d1"), 900, 101).expect("take over"));

    assert!(!do_renew(&conn, &id("d1"), 100, 950).expect("renew the old"));
    do_requeue(&conn, &id("d1"), 100, 990, "late").expect("requeue");
    do_fail(&conn, &id("d1"), 100, "late").expect("fail");
    do_fail_canceled(&conn, &id("d1"), 100, "late", &[]).expect("fail");
    assert_eq!(state(&conn, "d1"), Some(SendState::Sending { since: 900 }));

    // Its holder renews it, and records what happened.
    assert!(do_renew(&conn, &id("d1"), 900, 960).expect("renew"));
    assert!(!do_renew(&conn, &id("d1"), 900, 970).expect("renewed already"));
    do_fail(&conn, &id("d1"), 960, "refused").expect("fail");
    assert!(matches!(state(&conn, "d1"), Some(SendState::Failed { .. })));
}
