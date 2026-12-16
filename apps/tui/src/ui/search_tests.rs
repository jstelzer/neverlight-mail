use neverlight_mail_core::policy::Response;

use super::*;

#[test]
fn before_the_server_the_hint_says_what_the_device_covers() {
    let hint = coverage(&ServerStatus::NotAsked, 3).expect("a hint");
    assert!(hint.contains("this device"), "{hint}");
    assert!(hint.contains("opened"), "{hint}");
    assert!(hint.contains("Enter searches the server"), "{hint}");
}

#[test]
fn no_local_matches_still_points_at_the_server() {
    let hint = coverage(&ServerStatus::NotAsked, 0).expect("a hint");
    assert!(hint.contains("No matches on this device"), "{hint}");
    assert!(hint.contains("Enter searches the server"), "{hint}");
}

#[test]
fn asking_says_so_and_an_answer_needs_no_hint() {
    assert_eq!(
        coverage(&ServerStatus::Asking, 2),
        Some(" Searching the server… ")
    );
    let answered = ServerStatus::Answered {
        more: false,
        failed: vec![("a".into(), Response::Reconnect)],
    };
    assert_eq!(coverage(&answered, 0), None);
}
