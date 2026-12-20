use super::*;

const STUCK: f64 = 90.0;

#[test]
fn swift_seconds_drive_the_gate() {
    let mut gate = ffi_refresh_gate();
    assert_eq!(ffi_refresh_stuck_after_secs(), STUCK);
    let FfiRefreshDecision::Start { ticket } = gate.request(FfiUrgency::Routine, 1000.0) else {
        panic!("an idle gate starts");
    };
    assert_eq!(gate.running(), Some(ticket));
    assert!(matches!(
        gate.request(FfiUrgency::Routine, 1001.0),
        FfiRefreshDecision::Queued
    ));
    assert!(gate.is_queued());
    assert!(!gate.is_stuck(1000.0 + STUCK - 1.0));
    assert!(gate.is_stuck(1000.0 + STUCK));
    assert!(matches!(gate.finish(ticket + 1), FfiFinish::Stale));
    assert!(matches!(gate.finish(ticket), FfiFinish::RunQueued));
    assert_eq!(gate.running(), None);
    // 0.5 s after the start: a routine request is throttled.
    let mut gate = ffi_refresh_gate();
    let FfiRefreshDecision::Start { ticket } = gate.request(FfiUrgency::Routine, 5.0) else {
        panic!("an idle gate starts");
    };
    assert!(matches!(gate.finish(ticket), FfiFinish::Done));
    assert!(matches!(
        gate.request(FfiUrgency::Routine, 5.5),
        FfiRefreshDecision::Throttled { since_last_ms: 500 }
    ));
}

#[test]
fn a_stuck_refresh_restarts_and_a_gate_never_used_is_not_stuck() {
    let mut gate = ffi_refresh_gate();
    assert!(!gate.is_stuck(1e9));
    let FfiRefreshDecision::Start { ticket } = gate.request(FfiUrgency::Forced, 0.0) else {
        panic!("an idle gate starts");
    };
    let FfiRefreshDecision::Restart {
        abandoned,
        ticket: next,
    } = gate.request(FfiUrgency::Forced, STUCK)
    else {
        panic!("a stuck refresh restarts");
    };
    assert_eq!(abandoned, ticket);
    assert!(matches!(gate.finish(ticket), FfiFinish::Stale));
    assert!(matches!(gate.finish(next), FfiFinish::Done));
}

#[test]
fn only_the_last_sync_retry_is_due_and_a_success_cancels_it() {
    let mut retry = ffi_sync_retry();
    assert!(!retry.due(0), "nothing scheduled");
    let first = retry.failed();
    assert_eq!(first.after_secs, 5.0);
    assert!(retry.due(first.ticket));

    let second = retry.failed();
    assert_eq!(second.after_secs, 15.0);
    assert!(!retry.due(first.ticket));
    assert!(retry.due(second.ticket));

    retry.succeeded();
    assert!(!retry.due(second.ticket));
    assert_eq!(retry.failed().after_secs, 5.0, "backoff starts over");
}

#[test]
fn mark_read_choices_cross_as_cores() {
    let all: Vec<_> = (0..ffi_mark_read_count()).map(ffi_mark_read_at).collect();
    let delays: Vec<_> = all.iter().map(|c| ffi_mark_read_delay_ms(*c)).collect();
    assert_eq!(
        delays,
        [Some(0), Some(2000), Some(5000), Some(10_000), None]
    );
    assert!(matches!(ffi_mark_read_default(), FfiMarkRead::After5s));
    for choice in all {
        let back = ffi_mark_read_from_key(&ffi_mark_read_key(choice));
        assert_eq!(ffi_mark_read_label(back), ffi_mark_read_label(choice));
    }
    assert!(matches!(
        ffi_mark_read_from_key("later"),
        FfiMarkRead::After5s
    ));
    assert!(matches!(ffi_mark_read_at(99), FfiMarkRead::Never));
}
