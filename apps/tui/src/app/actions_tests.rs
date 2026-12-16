use neverlight_mail_core::error::{Failure, Recovery};
use neverlight_mail_core::models::ThreadSummary;

use super::*;
use crate::app::test_support::{app, email, folder, show_server_hits};
use crate::app::{BgResult, Lane};

fn thread(id: &str, mailbox: &str, at: i64) -> ThreadSummary {
    ThreadSummary::single(email("a", &format!("e-{id}"), id, mailbox, at))
}

fn listed(app: &App) -> Vec<&str> {
    app.threads.iter().map(|t| t.thread_id.as_str()).collect()
}

/// The server refused `moved`'s move.
fn fail(app: &mut App, moved: MovedRow) {
    let account_id = moved.thread.account_id.clone();
    let lane_epoch = app.account_lane_epoch(&account_id, Lane::Mutation);
    app.apply(BgResult::MoveOp {
        account_id,
        lane_epoch,
        destination_name: "archive".into(),
        thread: Box::new(Some(moved)),
        result: Err(Failure {
            recovery: Recovery::Permanent,
            message: "refused".into(),
        }),
    });
}

fn two_folders() -> App {
    app(vec![(
        "a",
        vec![
            folder("mb-1", "Inbox", Some("inbox")),
            folder("mb-2", "Archive", Some("archive")),
        ],
    )])
}

#[test]
fn a_failed_move_in_a_folder_is_put_back_selected() {
    let mut app = two_folders();
    app.threads = vec![
        thread("t1", "mb-1", 300),
        thread("t2", "mb-1", 200),
        thread("t3", "mb-1", 100),
    ];
    app.selected_thread = 1;
    let moved = app.remove_selected();
    fail(&mut app, moved);

    assert_eq!(listed(&app), vec!["t1", "t2", "t3"]);
    assert_eq!(app.selected_thread, 1);
    assert!(app.status.starts_with("Move error"), "{}", app.status);
}

#[test]
fn a_failed_move_in_a_search_is_put_back_selected() {
    let mut app = two_folders();
    show_server_hits(
        &mut app,
        "a",
        vec![
            email("a", "e3", "t3", "mb-1", 300),
            email("a", "e2", "t2", "mb-1", 200),
            email("a", "e1", "t1", "mb-1", 100),
        ],
    );
    app.selected_thread = 1;
    let moved = app.remove_selected();
    app.selected_thread = 0;
    fail(&mut app, moved);

    assert_eq!(listed(&app), vec!["t3", "t2", "t1"]);
    assert_eq!(app.selected_thread, 1);
}

#[test]
fn a_failed_move_from_a_search_left_since_leaves_the_folder_alone() {
    let mut app = two_folders();
    show_server_hits(&mut app, "a", vec![email("a", "e7", "t7", "mb-2", 700)]);
    let moved = app.remove_selected();
    app.leave_search();
    app.threads = vec![thread("t1", "mb-1", 100)];
    fail(&mut app, moved);

    assert_eq!(listed(&app), vec!["t1"]);
}

#[test]
fn a_failed_move_from_another_folder_isnt_listed_in_this_one() {
    let mut app = two_folders();
    app.threads = vec![thread("t1", "mb-1", 100)];
    let moved = app.remove_selected();
    app.selected_folder = 1;
    app.threads = vec![thread("t5", "mb-2", 500)];
    fail(&mut app, moved);

    assert_eq!(listed(&app), vec!["t5"]);
}

#[test]
fn a_failed_move_after_a_reload_is_selected_not_listed_twice() {
    let mut app = two_folders();
    app.threads = vec![thread("t1", "mb-1", 200), thread("t2", "mb-1", 100)];
    let moved = app.remove_selected();
    // A refresh while the move was out listed the thread again.
    app.threads = vec![thread("t1", "mb-1", 200), thread("t2", "mb-1", 100)];
    app.selected_thread = 1;
    fail(&mut app, moved);

    assert_eq!(listed(&app), vec!["t1", "t2"]);
    assert_eq!(app.selected_thread, 0);
}
