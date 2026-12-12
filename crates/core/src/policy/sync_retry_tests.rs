use super::*;
use crate::engine::error::Recovery;
use crate::engine::policy::{Doing, Response, respond};

#[test]
fn the_wait_backs_off_with_consecutive_failures() {
    let mut retry = SyncRetry::new();
    let waits: Vec<u64> = (0..5).map(|_| retry.failed().after.as_secs()).collect();
    assert_eq!(waits, [5, 15, 30, 60, 60]);
    assert_eq!(retry.failures(), 5);
}

#[test]
fn a_sync_that_works_starts_the_backoff_over() {
    let mut retry = SyncRetry::new();
    retry.failed();
    retry.failed();
    retry.succeeded();
    assert_eq!(retry.failures(), 0);
    assert_eq!(retry.failed().after.as_secs(), 5);
}

#[test]
fn only_the_latest_retry_runs_and_a_success_cancels_it() {
    let mut retry = SyncRetry::new();
    let first = retry.failed().ticket;
    assert!(retry.due(first));

    let second = retry.failed().ticket;
    assert!(!retry.due(first), "superseded by the newer failure");
    assert!(retry.due(second));

    retry.succeeded();
    assert!(!retry.due(second), "a sync since made it moot");
}

#[test]
fn only_a_sync_that_can_be_retried_schedules_one() {
    // RetryLater during a sync is the one response that comes here; the
    // rest reconnect, prompt, resync, or report and are never retried.
    assert_eq!(
        respond(Recovery::RetryLater, Doing::Sync),
        Response::RetryLater
    );
    assert_eq!(respond(Recovery::Permanent, Doing::Sync), Response::Report);
    assert_eq!(
        respond(Recovery::RetryLater, Doing::Action),
        Response::Report
    );
}
