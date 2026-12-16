use cosmic::app::Core;
use neverlight_mail_core::config::{
    AccountCapabilities, AccountConfig, AuthMethod, HistorySync, LayoutConfig,
};
use neverlight_mail_core::email::{SearchHit, SearchPage};
use neverlight_mail_core::error::{Failure, Recovery};
use neverlight_mail_core::models::{Folder, MessageSummary, ThreadSummary};
use neverlight_mail_core::search::{Results, SearchOrder};
use neverlight_mail_core::store::CacheHandle;

use super::*;
use crate::app::{AccountState, SearchPhase};

fn folder(mailbox_id: &str, name: &str, role: &str) -> Folder {
    Folder {
        name: name.into(),
        path: name.into(),
        unread_count: 0,
        total_count: 0,
        mailbox_id: mailbox_id.into(),
        role: Some(role.into()),
        sort_order: 0,
        parent_id: None,
        rights: Default::default(),
    }
}

fn email(thread: &str, mailbox: &str, at: i64) -> MessageSummary {
    MessageSummary {
        account_id: "a".into(),
        email_id: format!("e-{thread}"),
        subject: format!("subject {thread}"),
        from: "bob@example.com".into(),
        to: String::new(),
        cc: String::new(),
        date: String::new(),
        is_read: true,
        is_starred: false,
        has_attachments: false,
        thread_id: Some(thread.into()),
        mailbox_ids: vec![mailbox.into()],
        timestamp: at,
        message_id: String::new(),
        in_reply_to: None,
        reply_to: None,
    }
}

fn thread(id: &str, mailbox: &str, at: i64) -> ThreadSummary {
    ThreadSummary::single(email(id, mailbox, at))
}

/// Account "a" with an Inbox (mb-1) and an Archive (mb-2), the Inbox
/// selected, nothing connected.
fn model() -> AppModel {
    let cache = CacheHandle::open_in_memory().ok();
    let mut app = AppModel::build(Core::default(), cache, &LayoutConfig::default());
    let config = AccountConfig {
        id: "a".into(),
        label: "a".into(),
        jmap_url: String::new(),
        username: "a".into(),
        auth: AuthMethod::AppPassword {
            token: String::new(),
        },
        email_addresses: Vec::new(),
        capabilities: AccountCapabilities::default(),
        history_sync: HistorySync::Off,
    };
    let mut account = AccountState::new(config);
    account.folders = vec![
        folder("mb-1", "Inbox", "inbox"),
        folder("mb-2", "Archive", "archive"),
    ];
    app.accounts.push(account);
    app.active_account = Some(0);
    app.selected_folder = Some(0);
    app
}

fn listed(app: &AppModel) -> Vec<&str> {
    app.threads.iter().map(|t| t.thread_id.as_str()).collect()
}

/// A search showing what the server found.
fn searching(app: &mut AppModel, emails: Vec<MessageSummary>) {
    let mut results = Results::new(SearchOrder::Newest, Vec::new());
    results.asking("a");
    let hits = emails
        .into_iter()
        .map(|email| SearchHit {
            email,
            snippet: None,
        })
        .collect();
    let page = SearchPage {
        hits,
        total: None,
        next: None,
    };
    results.server_page("a", page);
    app.search.results = Some(results);
    app.search_phase = SearchPhase::Results;
    app.show_search_rows();
}

/// Row `index`'s move started, as `run_move_intent` starts it.
fn start_move(app: &mut AppModel, index: usize) -> (ThreadIdentity, u64) {
    let thread = ThreadIdentity::of(&app.threads[index]);
    let (_, epoch) = app.begin_move(&thread, index).expect("a row to move");
    (thread, epoch)
}

/// The server refused that move.
fn fail(app: &mut AppModel, (thread, epoch): (ThreadIdentity, u64)) {
    let source = MailboxIdentity {
        account_id: thread.account_id.clone(),
        mailbox_id: thread.mailbox_id.clone(),
    };
    let _ = app.handle_actions(Message::MoveOpComplete {
        thread,
        source,
        epoch,
        result: Err(Failure {
            recovery: Recovery::Permanent,
            message: "refused".into(),
        }),
    });
}

#[test]
fn a_failed_move_in_a_folder_is_put_back_selected() {
    let mut app = model();
    app.threads = vec![
        thread("t1", "mb-1", 300),
        thread("t2", "mb-1", 200),
        thread("t3", "mb-1", 100),
    ];
    let moving = start_move(&mut app, 1);
    app.selected_thread = Some(0);
    fail(&mut app, moving);

    assert_eq!(listed(&app), vec!["t1", "t2", "t3"]);
    assert_eq!(app.selected_thread, Some(1));
}

#[test]
fn a_failed_move_in_a_search_is_put_back_selected() {
    let mut app = model();
    searching(
        &mut app,
        vec![
            email("t3", "mb-1", 300),
            email("t2", "mb-1", 200),
            email("t1", "mb-1", 100),
        ],
    );
    let moving = start_move(&mut app, 1);
    assert_eq!(listed(&app), vec!["t3", "t1"]);
    fail(&mut app, moving);

    assert_eq!(listed(&app), vec!["t3", "t2", "t1"]);
    assert_eq!(app.selected_thread, Some(1));
}

#[test]
fn a_failed_move_from_a_search_left_since_leaves_the_folder_alone() {
    let mut app = model();
    searching(&mut app, vec![email("t7", "mb-2", 700)]);
    let moving = start_move(&mut app, 0);
    app.leave_search();
    app.threads = vec![thread("t1", "mb-1", 100)];
    fail(&mut app, moving);

    assert_eq!(listed(&app), vec!["t1"]);
}

#[test]
fn a_failed_move_from_another_folder_isnt_listed_in_this_one() {
    let mut app = model();
    app.threads = vec![thread("t1", "mb-1", 100)];
    let moving = start_move(&mut app, 0);
    app.selected_folder = Some(1);
    app.threads = vec![thread("t5", "mb-2", 500)];
    fail(&mut app, moving);

    assert_eq!(listed(&app), vec!["t5"]);
}

#[test]
fn a_failed_move_after_a_reload_is_selected_not_listed_twice() {
    let mut app = model();
    app.threads = vec![thread("t1", "mb-1", 200), thread("t2", "mb-1", 100)];
    let moving = start_move(&mut app, 0);
    // A refresh while the move was out listed the thread again.
    app.threads = vec![thread("t1", "mb-1", 200), thread("t2", "mb-1", 100)];
    app.selected_thread = Some(1);
    fail(&mut app, moving);

    assert_eq!(listed(&app), vec!["t1", "t2"]);
    assert_eq!(app.selected_thread, Some(0));
}
