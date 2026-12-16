use std::time::{Duration, Instant};

use super::*;

const LONG: Duration = Duration::from_secs(300);

fn waiter(accounts: &[(&str, &Arc<Push>)]) -> FfiPushWaiter {
    let waiter = ffi_push_waiter();
    for (id, push) in accounts {
        waiter.add((*id).to_owned(), push);
    }
    waiter
}

#[tokio::test]
async fn one_accounts_change_returns_at_once_while_another_is_quiet() {
    // #253: a quiet account mustn't hold back another's change.
    let (a, b) = (Push::idle(), Push::idle());
    let waiter = waiter(&[("a", &a), ("b", &b)]);
    let pushed = Arc::clone(&b);
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        pushed.changed(["Email".to_owned()]);
    });

    let started = Instant::now();
    let change = waiter.wait_for(LONG).await;
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    assert!(matches!(change.kind, FfiPushKind::Changed));
    assert_eq!(
        (change.account_id.as_str(), change.types.as_str()),
        ("b", "Email")
    );
}

#[tokio::test]
async fn a_change_nobody_handled_is_reported_to_the_next_wait() {
    // #254: a wait whose caller went away must not take the change with it.
    let a = Push::idle();
    a.changed(["Email".to_owned()]);
    let first = waiter(&[("a", &a)]).wait_for(LONG).await;
    assert!(matches!(first.kind, FfiPushKind::Changed));
    // The caller was cancelled: nothing is marked seen.

    let again = waiter(&[("a", &a)]).wait_for(LONG).await;
    assert!(matches!(again.kind, FfiPushKind::Changed));
    assert_eq!((again.count, again.types.as_str()), (first.count, "Email"));
}

#[tokio::test]
async fn a_handled_change_isnt_reported_again_but_a_newer_one_is() {
    let a = Push::idle();
    a.changed(["Email".to_owned()]);
    let first = waiter(&[("a", &a)]).wait_for(LONG).await;
    a.changed(["Mailbox".to_owned()]); // while Swift handled the first
    let waiter_a = waiter(&[("a", &a)]);
    waiter_a.seen("a".into(), first.count);

    let next = waiter(&[("a", &a)]).wait_for(LONG).await;
    assert!(matches!(next.kind, FfiPushKind::Changed));
    assert_eq!(next.count, first.count + 1);
    waiter_a.seen("a".into(), next.count);
    assert_eq!(a.pending(), None);
    let quiet = waiter(&[("a", &a)]).wait_for(Duration::ZERO).await;
    assert!(matches!(quiet.kind, FfiPushKind::Nothing));
}

#[tokio::test]
async fn a_stop_is_reported_until_handled() {
    let a = Push::idle();
    a.stop_for_test(Stop::Poll);
    let stopped = waiter(&[("a", &a)]).wait_for(LONG).await;
    assert!(matches!(stopped.kind, FfiPushKind::Poll));
    let again = waiter(&[("a", &a)]).wait_for(LONG).await;
    assert!(matches!(again.kind, FfiPushKind::Poll));

    a.seen(again.count);
    assert_eq!(a.pending(), None);
}

#[tokio::test]
async fn a_dropped_session_is_no_longer_waited_on() {
    let a = Push::idle();
    let waiter = waiter(&[("a", &a)]);
    a.changed(["Email".to_owned()]);
    drop(a);
    let change = waiter.wait_for(Duration::ZERO).await;
    assert!(matches!(change.kind, FfiPushKind::Nothing));
}

#[tokio::test]
async fn nothing_after_the_timeout() {
    let a = Push::idle();
    let started = Instant::now();
    let change = waiter(&[("a", &a)]).wait_for(Duration::from_secs(1)).await;
    assert!(matches!(change.kind, FfiPushKind::Nothing));
    assert!(started.elapsed() >= Duration::from_millis(900));
}

#[tokio::test]
async fn handling_a_replaced_sessions_change_leaves_the_new_sessions_alone() {
    // A reconnect replaces the session while Swift handles a change: what
    // it handled is marked on the old push, never the new one's.
    let old = Push::idle();
    old.changed(["Email".to_owned()]);
    old.changed(["Email".to_owned()]);
    let waiter = waiter(&[("a", &old)]);
    let change = waiter.wait_for(LONG).await;

    let new = Push::idle();
    new.changed(["Mailbox".to_owned()]);
    waiter.seen("a".into(), change.count);
    assert_eq!(old.pending(), None);
    assert!(new.pending().is_some());
}

#[test]
fn a_reopened_stream_reports_every_type() {
    // #257: what changed while the stream was down wasn't pushed.
    let pushed = StateChange {
        changed: [("Email".to_owned(), "s2".to_owned())].into(),
        cause: ChangeCause::Pushed,
    };
    assert_eq!(changed_types(pushed), ["Email"]);
    let reopened = StateChange {
        changed: Default::default(),
        cause: ChangeCause::Reopened,
    };
    assert_eq!(changed_types(reopened), ["*"]);
}
