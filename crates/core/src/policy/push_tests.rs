use std::time::Duration;

use super::*;

#[test]
fn a_clean_close_reopens_promptly() {
    assert_eq!(
        push_ended(PushEnded::Closed, 0),
        PushResponse::Relisten {
            after: RELISTEN_AFTER_CLOSE
        }
    );
}

#[test]
fn a_dropped_stream_backs_off_and_keeps_the_session() {
    let waits: Vec<_> = (1..6)
        .map(|n| match push_ended(PushEnded::Dropped, n) {
            PushResponse::Relisten { after } => after,
            other => panic!("a dropped stream relistens, got {other:?}"),
        })
        .collect();
    let secs = |s| Duration::from_secs(s);
    assert_eq!(waits, [secs(5), secs(15), secs(30), secs(60), secs(60)]);
}

#[test]
fn a_rejected_stream_reconnects_and_no_push_polls() {
    assert_eq!(push_ended(PushEnded::Rejected, 1), PushResponse::Reconnect);
    assert_eq!(push_ended(PushEnded::Unavailable, 1), PushResponse::Poll);
}

#[test]
fn polling_is_gentle() {
    // Privacy and battery: no faster than a minute, and push is tried again.
    assert!(POLL_INTERVAL >= Duration::from_secs(60));
    assert!(PUSH_REPROBE_AFTER > POLL_INTERVAL);
}
