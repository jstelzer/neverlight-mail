use neverlight_mail_core::error::{Failure, Recovery};
use neverlight_mail_core::models::ThreadSummary;

use super::*;
use crate::app::BgResult;
use crate::app::test_support::{app, email, folder, show_server_hits};

fn thread(id: &str, mailbox: &str, at: i64) -> ThreadSummary {
    ThreadSummary::single(email("a", &format!("e-{id}"), id, mailbox, at))
}

fn listed(app: &App) -> Vec<&str> {
    app.threads.iter().map(|t| t.thread_id.as_str()).collect()
}

/// The server refused `moved`'s move.
fn fail(app: &mut App, moved: MovedRow) {
    let account_id = moved.thread.account_id.clone();
    app.apply(BgResult::MoveOp {
        account_id,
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

/// A client whose every request fails before leaving the machine.
fn offline_client() -> neverlight_mail_core::client::JmapClient {
    use neverlight_mail_core::session::JmapSession;
    let session = JmapSession::for_test("not a url");
    neverlight_mail_core::client::JmapClient::new("not a url".into(), &session, "Bearer x".into())
        .expect("client")
}

/// Two flag changes in a row on one account: the second waits for the
/// first instead of abandoning it (#294). An abandoned one could stop after
/// the server applied it and before the cache settled, or land after the
/// next; here both run and both failures put their rows back.
#[tokio::test]
async fn a_second_flag_change_doesnt_abandon_the_first() {
    let mut app = two_folders();
    app.accounts[0].client = Some(offline_client());
    let unread = |id: &str, at| {
        let mut t = thread(id, "mb-1", at);
        t.unread_count = 1;
        t.latest.is_read = false;
        t.mailbox_emails[0].is_read = false;
        t
    };
    app.threads = vec![unread("t1", 300), unread("t2", 200)];

    app.selected_thread = 0;
    app.toggle_read();
    app.selected_thread = 1;
    app.toggle_read();
    assert!(
        app.threads.iter().all(|t| t.unread_count == 0),
        "shown read at once"
    );

    for _ in 0..2 {
        let result = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let result = app.bg_rx.recv().await.expect("a result");
                if matches!(result, BgResult::FlagOp { .. }) {
                    return result;
                }
            }
        })
        .await
        .expect("each change reports");
        app.apply(result);
    }
    assert!(
        app.threads.iter().all(|t| t.unread_count == 1),
        "both failed changes are put back"
    );
}
