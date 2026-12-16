use super::*;

#[test]
fn a_read_with_no_change_since_is_current() {
    let guard = ReadGuard::new();
    let read = guard.reading();
    assert!(guard.current(read));
}

#[test]
fn a_change_after_a_read_was_sent_makes_it_stale() {
    let mut guard = ReadGuard::new();
    let read = guard.reading();
    guard.changed();
    assert!(!guard.current(read));
}

#[test]
fn a_read_sent_after_the_change_is_current() {
    let mut guard = ReadGuard::new();
    let early = guard.reading();
    guard.changed();
    let late = guard.reading();
    assert!(!guard.current(early));
    assert!(guard.current(late));
    // Two reads out at once, no change: both may apply, in either order.
    let again = guard.reading();
    assert!(guard.current(late) && guard.current(again));
}
