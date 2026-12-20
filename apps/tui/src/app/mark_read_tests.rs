use neverlight_mail_core::models::ThreadSummary;

use super::*;
use crate::app::test_support::{app, email, folder};

fn thread(id: &str, unread: u32) -> ThreadSummary {
    ThreadSummary {
        unread_count: unread,
        ..ThreadSummary::single(email("a", &format!("e-{id}"), id, "mb-1", 1))
    }
}

#[test]
fn due_only_for_the_open_selected_unread_thread_and_the_newest_wait() {
    let t = thread("t1", 1);
    assert!(due(3, 3, "t1", Some("t1"), Some(&t)));
    assert!(
        !due(2, 3, "t1", Some("t1"), Some(&t)),
        "a newer wait started"
    );
    assert!(
        !due(3, 3, "t1", Some("t2"), Some(&t)),
        "another conversation is open"
    );
    assert!(
        !due(3, 3, "t1", None, Some(&t)),
        "the conversation was closed"
    );
    let other = thread("t2", 1);
    assert!(
        !due(3, 3, "t1", Some("t1"), Some(&other)),
        "the selection moved"
    );
    let read = thread("t1", 0);
    assert!(!due(3, 3, "t1", Some("t1"), Some(&read)), "already read");
    assert!(!due(3, 3, "t1", Some("t1"), None));
}

#[test]
fn opening_a_conversation_or_pressing_r_drops_the_wait_before() {
    let mut app = app(vec![("a", vec![folder("mb-1", "Inbox", Some("inbox"))])]);
    let read = thread("t1", 0);
    // A read thread starts no wait, but still drops the one before.
    let before = app.mark_read_epoch;
    app.start_mark_read(&read);
    assert_ne!(app.mark_read_epoch, before);
    let opened = app.mark_read_epoch;
    app.toggle_read();
    assert_ne!(app.mark_read_epoch, opened, "R is the answer now");
}
