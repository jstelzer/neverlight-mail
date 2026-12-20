use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::rights::MailboxRights;
use neverlight_mail_core::session::JmapSession;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::*;
use crate::app::BgResult;
use crate::app::test_support::{app, email, folder, show_server_hits};

fn thread(id: &str, mailbox: &str) -> ThreadSummary {
    ThreadSummary::single(email("a", &format!("e-{id}"), id, mailbox, 100))
}

fn at(id: &str, path: &str) -> Folder {
    let mut folder = folder(id, path.rsplit('/').next().unwrap_or(path), None);
    folder.path = path.into();
    folder
}

/// Inbox, two folders named Plans, and one that takes no mail.
fn opened() -> App {
    let mut closed = at("mb-ro", "Shared");
    closed.rights = MailboxRights::ALL.without(Right::AddItems);
    let folders = vec![
        folder("mb-in", "Inbox", Some("inbox")),
        at("mb-wp", "Work/Plans"),
        at("mb-hp", "Home/Plans"),
        closed,
    ];
    let mut app = app(vec![("a", folders)]);
    app.threads = vec![thread("t1", "mb-in"), thread("t2", "mb-in")];
    app.open_move_picker();
    app
}

fn paths(app: &App) -> Vec<&str> {
    let picker = app.move_picker.as_ref().expect("open");
    picker.shown().iter().map(|d| d.path.as_str()).collect()
}

fn press(app: &mut App, keys: &str) {
    for c in keys.chars() {
        app.handle_move_key(KeyCode::Char(c));
    }
}

/// A client whose every request fails before leaving the machine.
fn offline(app: &mut App, account_idx: usize) {
    let session = JmapSession::for_test("not a url");
    let client = JmapClient::new("not a url".into(), &session, "Bearer x".into()).expect("client");
    app.accounts[account_idx].client = Some(client);
}

async fn move_result(app: &mut App) -> BgResult {
    let wait = std::time::Duration::from_secs(10);
    tokio::time::timeout(wait, async {
        loop {
            let result = app.bg_rx.recv().await.expect("a result");
            if matches!(result, BgResult::MoveOp { .. }) {
                return result;
            }
        }
    })
    .await
    .expect("the move reports")
}

#[test]
fn it_offers_the_other_folders_that_take_mail_by_path() {
    let mut app = opened();
    assert_eq!(paths(&app), vec!["Work/Plans", "Home/Plans"]);
    press(&mut app, "HOME");
    assert_eq!(paths(&app), vec!["Home/Plans"]);
    press(&mut app, "x");
    assert!(paths(&app).is_empty());
    app.handle_move_key(KeyCode::Enter);
    assert!(app.move_picker.is_some(), "nothing picked, nothing moved");
    assert_eq!(app.threads.len(), 2);
}

#[test]
fn a_folder_mail_cant_leave_says_so() {
    let mut app = opened();
    app.move_picker = None;
    app.accounts[0].folders[0].rights = MailboxRights::ALL.without(Right::RemoveItems);
    app.open_move_picker();
    assert!(app.move_picker.is_none());
    assert_eq!(app.status, "You can't move or delete messages from Inbox");
}

#[test]
fn an_account_not_connected_keeps_the_row_and_says_so() {
    let mut app = opened();
    app.handle_move_key(KeyCode::Enter);
    assert_eq!(app.threads.len(), 2);
    assert_eq!(app.status, "a isn't connected");
}

#[tokio::test]
async fn a_failed_move_puts_the_row_back_and_says_why() {
    let mut app = opened();
    offline(&mut app, 0);
    app.handle_move_key(KeyCode::Down);
    app.handle_move_key(KeyCode::Enter);
    assert_eq!(app.threads.len(), 1, "out of the list at once");

    let result = move_result(&mut app).await;
    let BgResult::MoveOp {
        destination_name, ..
    } = &result
    else {
        unreachable!("move_result returns moves");
    };
    assert_eq!(destination_name, "Home/Plans");
    app.apply(result);
    assert_eq!(app.threads.len(), 2);
    assert_eq!(app.threads[0].thread_id, "t1");
    assert!(app.status.starts_with("Move error"), "{}", app.status);
}

/// A refresh lists new mail above it while the picker is open: the one it
/// was opened on moves, not the row now selected.
#[tokio::test]
async fn it_moves_the_conversation_it_opened_on() {
    let mut app = opened();
    offline(&mut app, 0);
    app.threads.insert(0, thread("new", "mb-in"));
    app.selected_thread = 0;
    app.handle_move_key(KeyCode::Enter);
    let left: Vec<_> = app.threads.iter().map(|t| t.thread_id.as_str()).collect();
    assert_eq!(left, vec!["new", "t2"]);
}

#[test]
fn a_conversation_gone_from_the_list_isnt_moved() {
    let mut app = opened();
    app.threads = vec![thread("t2", "mb-in")];
    app.handle_move_key(KeyCode::Enter);
    assert_eq!(app.threads.len(), 1);
    assert!(app.status.starts_with("Not moved"), "{}", app.status);
}

/// An `in:all` result of another account than the active one (#237).
#[tokio::test]
async fn a_search_result_moves_within_its_own_account() {
    let mut app = app(vec![
        (
            "a",
            vec![folder("mb-1", "Inbox", Some("inbox")), at("mb-2", "A only")],
        ),
        (
            "b",
            vec![folder("mb-1", "Inbox", Some("inbox")), at("mb-2", "B only")],
        ),
    ]);
    offline(&mut app, 1);
    show_server_hits(&mut app, "b", vec![email("b", "e1", "t1", "mb-1", 100)]);
    app.open_move_picker();
    assert_eq!(paths(&app), vec!["B only"]);
    app.handle_move_key(KeyCode::Enter);
    let BgResult::MoveOp { account_id, .. } = move_result(&mut app).await else {
        unreachable!("move_result returns moves");
    };
    assert_eq!(account_id, "b");
}

#[test]
fn the_picker_is_drawn_with_the_folders_and_the_filter() {
    let mut app = opened();
    press(&mut app, "pl");
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).expect("terminal");
    terminal
        .draw(|frame| crate::ui::render(frame, &mut app))
        .expect("draw");
    let screen = terminal.backend().to_string();
    for text in ["Folder: pl_", "Work/Plans", "Home/Plans", "Move to"] {
        assert!(screen.contains(text), "{text} in {screen}");
    }
}
