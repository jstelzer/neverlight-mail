use super::*;

fn label(id: &str) -> String {
    format!("<{id}>")
}

#[test]
fn the_status_says_where_the_servers_are() {
    assert_eq!(
        summary(1, &ServerStatus::NotAsked, label),
        "1 result cached · Enter asks the server"
    );
    assert_eq!(
        summary(3, &ServerStatus::Asking, label),
        "3 results · asking the server…"
    );
    assert_eq!(
        summary(
            0,
            &ServerStatus::Answered {
                more: false,
                failed: vec![]
            },
            label
        ),
        "0 results"
    );
}

#[test]
fn a_failed_server_says_the_rows_are_cached_only() {
    let status = ServerStatus::Answered {
        more: true,
        failed: vec![
            ("a".into(), Response::Reconnect),
            ("b".into(), Response::PromptCredentials),
        ],
    };
    assert_eq!(
        summary(2, &status, label),
        "2 results · more at the end of the list · <a>: cached only, not connected \
         · <b>: cached only, sign in again"
    );
}

// -- The results while acting on them (#236-#238) --

use crate::app::test_support::{app, email, folder, move_selected_away, show_server_hits};
use neverlight_mail_core::models::PageEnd;

use super::super::ThreadsSource;

#[test]
fn an_in_all_result_moves_to_its_own_accounts_archive() {
    // #237: b's archive is mb-9; mb-2 is a's archive and b's inbox.
    let mut app = app(vec![
        (
            "a",
            vec![
                folder("mb-1", "Inbox", Some("inbox")),
                folder("mb-2", "Archive", Some("archive")),
            ],
        ),
        (
            "b",
            vec![
                folder("mb-2", "Inbox", Some("inbox")),
                folder("mb-9", "Archive", Some("archive")),
            ],
        ),
    ]);
    show_server_hits(&mut app, "b", vec![email("b", "e1", "t1", "mb-2", 100)]);
    assert_eq!(
        app.move_destination("archive"),
        Ok(Some((1, "mb-9".into())))
    );
}

#[test]
fn a_moved_result_leaves_the_others_their_own_rows() {
    // #236: the results lose the thread too, and stay in step with the list.
    let mut app = app(vec![("a", vec![folder("mb-1", "Inbox", Some("inbox"))])]);
    show_server_hits(
        &mut app,
        "a",
        vec![
            email("a", "e3", "t3", "mb-1", 300),
            email("a", "e2", "t2", "mb-1", 200),
            email("a", "e1", "t1", "mb-1", 100),
        ],
    );
    let moved = move_selected_away(&mut app);
    assert_eq!(moved.thread_id, "t3");
    let results = app
        .search
        .as_ref()
        .and_then(|s| s.results.as_ref())
        .expect("results");
    let rows: Vec<&str> = results.rows().map(|r| r.email.email_id.as_str()).collect();
    assert_eq!(rows, vec!["e2", "e1"]);
    let listed: Vec<&str> = app
        .threads
        .iter()
        .map(|t| t.latest.email_id.as_str())
        .collect();
    assert_eq!(listed, rows);
}

#[tokio::test]
async fn a_folder_load_sent_before_a_search_leaves_its_results() {
    // #238: the load was in flight when the search started.
    let mut app = app(vec![("a", vec![folder("mb-1", "Inbox", Some("inbox"))])]);
    let sent = app.lane_epoch(Lane::Folder);
    app.start_search();
    if let Some(search) = &mut app.search {
        search.query = "budget".into();
    }
    app.search_typed();
    show_server_hits(&mut app, "a", vec![email("a", "e1", "t1", "mb-1", 100)]);

    let folder_page = vec![ThreadSummary::single(email("a", "e9", "t9", "mb-1", 900))];
    app.apply(BgResult::Threads {
        account_idx: 0,
        lane_epoch: sent,
        folder_idx: 0,
        mailbox_id: "mb-1".into(),
        source: ThreadsSource::Synced,
        result: Ok((folder_page, PageEnd::End)),
    });
    let listed: Vec<&str> = app.threads.iter().map(|t| t.thread_id.as_str()).collect();
    assert_eq!(listed, vec!["t1"]);
}

/// A refresh running, as `request_refresh` starts one.
fn refresh_running(app: &mut App) {
    use neverlight_mail_core::policy::{RefreshDecision, Urgency};
    let decision = app
        .refresh_gate
        .request(Urgency::Forced, std::time::Instant::now());
    assert!(
        matches!(decision, RefreshDecision::Start(_)),
        "{decision:?}"
    );
}

fn searching(app: &mut App, query: &str) {
    app.start_search();
    if let Some(search) = &mut app.search {
        search.query = query.into();
    }
    app.search_typed();
}

#[tokio::test]
async fn typing_a_search_leaves_the_refresh_running() {
    // #238 without cancelling the lane: it also runs the sync.
    let mut app = app(vec![("a", vec![folder("mb-1", "Inbox", Some("inbox"))])]);
    let sync = tokio::spawn(std::future::pending::<()>());
    app.register_lane_task(Lane::Folder, sync);
    let epoch = app.lane_epoch(Lane::Folder);
    searching(&mut app, "budget");

    assert_eq!(app.lane_epoch(Lane::Folder), epoch);
    assert!(app.lane_tasks.folder.iter().all(|t| !t.is_finished()));
}

#[tokio::test]
async fn a_refresh_whose_page_lands_in_a_search_ends() {
    let mut app = app(vec![("a", vec![folder("mb-1", "Inbox", Some("inbox"))])]);
    refresh_running(&mut app);
    let sent = app.lane_epoch(Lane::Folder);
    searching(&mut app, "budget");

    app.apply(BgResult::Threads {
        account_idx: 0,
        lane_epoch: sent,
        folder_idx: 0,
        mailbox_id: "mb-1".into(),
        source: ThreadsSource::Synced,
        result: Ok((Vec::new(), PageEnd::End)),
    });
    assert_eq!(app.refresh_gate.running(), None);
}

#[tokio::test]
async fn a_refresh_whose_folders_land_in_a_search_ends() {
    let mut app = app(vec![("a", vec![folder("mb-1", "Inbox", Some("inbox"))])]);
    refresh_running(&mut app);
    let sent = app.lane_epoch(Lane::Folder);
    searching(&mut app, "budget");

    app.apply(BgResult::Folders {
        account_idx: 0,
        lane_epoch: sent,
        result: Ok(vec![folder("mb-1", "Inbox", Some("inbox"))]),
    });
    assert_eq!(app.refresh_gate.running(), None);
    assert!(app.search.is_some(), "the search is still up");
}

/// A client whose every request fails before leaving the machine.
fn offline_client() -> neverlight_mail_core::client::JmapClient {
    use neverlight_mail_core::session::JmapSession;
    let session = JmapSession::for_test("not a url");
    neverlight_mail_core::client::JmapClient::new("not a url".into(), &session, "Bearer x".into())
        .expect("client")
}

#[tokio::test]
async fn a_refresh_under_a_search_still_syncs_new_mail() {
    // #248: the refresh runs delta sync, then ends on its result, and the
    // search's rows stay.
    let mut app = app(vec![("a", vec![folder("mb-1", "Inbox", Some("inbox"))])]);
    app.accounts[0].client = Some(offline_client());
    refresh_running(&mut app);
    searching(&mut app, "budget");
    show_server_hits(&mut app, "a", vec![email("a", "e1", "t1", "mb-1", 100)]);

    let sent = app.lane_epoch(Lane::Folder);
    app.apply(BgResult::Folders {
        account_idx: 0,
        lane_epoch: sent,
        result: Ok(vec![folder("mb-1", "Inbox", Some("inbox"))]),
    });
    assert!(
        app.refresh_gate.running().is_some(),
        "the refresh waits for the sync"
    );

    let synced = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let result = app.bg_rx.recv().await.expect("a result");
            if matches!(
                result,
                BgResult::Threads {
                    source: ThreadsSource::Synced,
                    ..
                }
            ) {
                return result;
            }
        }
    })
    .await
    .expect("the sync ran");
    app.apply(synced);

    assert_eq!(app.refresh_gate.running(), None);
    assert!(app.search.is_some());
    let listed: Vec<&str> = app.threads.iter().map(|t| t.thread_id.as_str()).collect();
    assert_eq!(listed, vec!["t1"]);
}
