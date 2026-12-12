use std::time::{Duration, Instant};

use super::*;

fn started(decision: RefreshDecision) -> RefreshTicket {
    let RefreshDecision::Start(ticket) = decision else {
        panic!("expected Start, got {decision:?}");
    };
    ticket
}

#[test]
fn an_idle_lane_starts_and_finishes() {
    let t0 = Instant::now();
    let mut gate = RefreshGate::new();
    let ticket = started(gate.request(Urgency::Routine, t0));
    assert_eq!(gate.running(), Some(ticket));
    assert_eq!(gate.finish(ticket), Finish::Done);
    assert_eq!(gate.running(), None);
}

#[test]
fn a_request_while_running_queues_one_rerun() {
    let t0 = Instant::now();
    let mut gate = RefreshGate::new();
    let ticket = started(gate.request(Urgency::Forced, t0));
    let later = t0 + Duration::from_secs(1);
    assert_eq!(
        gate.request(Urgency::Routine, later),
        RefreshDecision::Queued
    );
    assert_eq!(
        gate.request(Urgency::Forced, later),
        RefreshDecision::Queued
    );
    assert!(gate.is_queued());
    assert_eq!(gate.finish(ticket), Finish::RunQueued);
    // The rerun is forced: never throttled.
    started(gate.request(Urgency::Forced, later));
}

#[test]
fn routine_requests_are_throttled_forced_ones_are_not() {
    let t0 = Instant::now();
    let mut gate = RefreshGate::new();
    let ticket = started(gate.request(Urgency::Routine, t0));
    gate.finish(ticket);
    let soon = t0 + Duration::from_millis(500);
    assert_eq!(
        gate.request(Urgency::Routine, soon),
        RefreshDecision::Throttled {
            since_last: Duration::from_millis(500)
        }
    );
    started(gate.request(Urgency::Forced, soon));
}

#[test]
fn a_routine_request_after_the_interval_starts() {
    let t0 = Instant::now();
    let mut gate = RefreshGate::new();
    let ticket = started(gate.request(Urgency::Routine, t0));
    gate.finish(ticket);
    started(gate.request(Urgency::Routine, t0 + REFRESH_MIN_INTERVAL));
}

#[test]
fn a_stuck_refresh_is_abandoned_and_its_late_end_is_stale() {
    let t0 = Instant::now();
    let mut gate = RefreshGate::new();
    let first = started(gate.request(Urgency::Forced, t0));
    assert!(!gate.is_stuck(t0 + REFRESH_STUCK_AFTER - Duration::from_secs(1)));
    assert_eq!(gate.stuck_at(), Some(t0 + REFRESH_STUCK_AFTER));
    let at = t0 + REFRESH_STUCK_AFTER;
    assert!(gate.is_stuck(at));
    let RefreshDecision::Restart { abandoned, ticket } = gate.request(Urgency::Routine, at) else {
        panic!("a stuck refresh restarts");
    };
    assert_eq!(abandoned, first);
    assert_ne!(ticket, first);
    assert_eq!(gate.finish(first), Finish::Stale);
    assert_eq!(gate.running(), Some(ticket));
    assert_eq!(gate.finish(ticket), Finish::Done);
}

#[test]
fn a_slow_refresh_is_not_stuck() {
    // Longer than one API request's timeout, still not stuck.
    let t0 = Instant::now();
    let mut gate = RefreshGate::new();
    started(gate.request(Urgency::Forced, t0));
    assert_eq!(
        gate.request(Urgency::Forced, t0 + Duration::from_secs(61)),
        RefreshDecision::Queued
    );
}

#[test]
fn finishing_twice_or_while_idle_is_stale() {
    let t0 = Instant::now();
    let mut gate = RefreshGate::new();
    let ticket = started(gate.request(Urgency::Forced, t0));
    assert_eq!(gate.finish(ticket), Finish::Done);
    assert_eq!(gate.finish(ticket), Finish::Stale);
}

#[test]
fn reset_forgets_the_running_refresh_and_the_throttle() {
    let t0 = Instant::now();
    let mut gate = RefreshGate::new();
    let ticket = started(gate.request(Urgency::Routine, t0));
    gate.reset();
    assert_eq!(gate.finish(ticket), Finish::Stale);
    let next = started(gate.request(Urgency::Routine, t0));
    assert_ne!(next, ticket);
}
