use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::models::ThreadSummary;
use neverlight_mail_core::session::JmapSession;

use super::*;
use crate::app::test_support::{app, email, folder};

fn inbox(unread: u32) -> Vec<Folder> {
    let mut work = folder("work", "Work", None);
    let mut inbox = folder("in", "Inbox", Some("inbox"));
    inbox.unread_count = unread;
    work.unread_count = 0;
    vec![inbox, work]
}

fn two_accounts() -> App {
    let mut app = app(vec![("a", inbox(0)), ("b", Vec::new())]);
    app.prefs.notify = Notify::On;
    app
}

fn offline() -> JmapClient {
    let session = JmapSession::for_test("not a url");
    JmapClient::new("not a url".into(), &session, "Bearer x".into()).expect("client")
}

fn sent(app: &mut App) -> String {
    String::from_utf8(app.take_notices()).unwrap()
}

#[test]
fn each_choice_has_its_bytes() {
    let seq = |notice, passage| {
        String::from_utf8(sequence(notice, passage, "Home", "New mail: 1 message")).unwrap()
    };
    use Passage::{Direct, Tmux};
    use TerminalNotice::{Bell, Osc9, Osc777};
    assert_eq!(seq(Osc9, Direct), "\x1b]9;New mail: 1 message (Home)\x07");
    assert_eq!(
        seq(Osc777, Direct),
        "\x1b]777;notify;Home;New mail: 1 message\x07"
    );
    assert_eq!(
        seq(Osc9, Tmux),
        "\x1bPtmux;\x1b\x1b]9;New mail: 1 message (Home)\x07\x1b\\"
    );
    assert_eq!(seq(Bell, Direct), "\x07");
    assert_eq!(seq(Bell, Tmux), "\x07", "tmux passes a bell by itself");
}

#[test]
fn a_label_cant_end_the_sequence_or_add_a_field() {
    let bytes = sequence(
        TerminalNotice::Osc777,
        Passage::Direct,
        "a;b\x07\x1b]0;x\u{9c}",
        "t",
    );
    assert_eq!(
        String::from_utf8(bytes).unwrap(),
        "\x1b]777;notify;a,b  ]0,x ;t\x07"
    );
}

#[test]
fn tmux_is_told_by_its_name_or_its_environment() {
    assert_eq!(Passage::detect(Some("tmux 3.8a"), false), Passage::Tmux);
    assert_eq!(Passage::detect(None, true), Passage::Tmux);
    assert_eq!(Passage::detect(Some("ghostty 1.2"), false), Passage::Direct);
    assert_eq!(Passage::detect(None, false), Passage::Direct);
}

#[test]
fn n_steps_through_every_choice_back_to_off() {
    let start = (Notify::Off, TerminalNotice::Osc9);
    let mut at = start;
    let mut labels = Vec::new();
    for _ in 0..4 {
        at = next(at.0, at.1);
        labels.push(label(at.0, at.1));
    }
    assert_eq!(at, start);
    labels.dedup();
    assert_eq!(labels.len(), 4);
}

#[test]
fn a_rise_is_announced_and_the_first_sync_or_a_fall_isnt() {
    let mut app = two_accounts();
    app.set_folders(0, inbox(5));
    assert_eq!(sent(&mut app), "", "nothing to compare with yet");
    app.set_folders(0, inbox(7));
    assert_eq!(
        sent(&mut app),
        "\x1b]9;New mail: 2 messages in Inbox (a)\x07"
    );
    app.set_folders(0, inbox(7));
    app.set_folders(0, inbox(3));
    assert_eq!(sent(&mut app), "");
}

#[test]
fn off_writes_nothing() {
    let mut app = two_accounts();
    app.prefs.notify = Notify::Off;
    app.set_folders(0, inbox(1));
    app.set_folders(0, inbox(9));
    assert!(app.take_notices().is_empty());
}

#[tokio::test]
async fn mail_this_client_moved_or_marked_unread_isnt_new() {
    let mut app = two_accounts();
    app.accounts[0].client = Some(offline());
    let mut before = inbox(1);
    app.set_folders(0, before.clone());
    let row = ThreadSummary {
        unread_count: 1,
        ..ThreadSummary::single(email("a", "e1", "t1", "in", 1))
    };
    app.threads = vec![row];
    app.move_selected(0, "work".into(), "Work".into());
    before[0].unread_count = 0;
    before[1].unread_count = 1;
    app.set_folders(0, before.clone());
    assert_eq!(sent(&mut app), "", "moved here");

    app.threads = vec![ThreadSummary::single(email("a", "e2", "t2", "in", 2))];
    app.toggle_read();
    assert_eq!(app.threads[0].unread_count, 1, "marked unread");
    before[0].unread_count = 1;
    app.set_folders(0, before);
    assert_eq!(sent(&mut app), "", "marked here");
}

#[tokio::test]
async fn another_accounts_mail_is_announced_and_its_folders_left_alone() {
    let mut app = two_accounts();
    app.apply_new_mail_check(1, Ok(inbox(1)));
    app.apply_new_mail_check(1, Ok(inbox(2)));
    assert_eq!(
        sent(&mut app),
        "\x1b]9;New mail: 1 message in Inbox (b)\x07"
    );
    assert!(
        app.accounts[1].folders.is_empty(),
        "switching to it still loads the rest of it"
    );
}

#[tokio::test]
async fn a_push_for_another_account_checks_it_once_at_a_time_and_only_when_on() {
    let mut app = two_accounts();
    app.accounts[1].client = Some(offline());
    let generation = app.accounts[1].watch_generation;
    let push = |app: &mut App| {
        app.apply(BgResult::PushStateChanged {
            account_idx: 1,
            watch_generation: generation,
        })
    };
    app.prefs.notify = Notify::Off;
    push(&mut app);
    assert_eq!(app.accounts[1].news.check, Check::Idle);
    app.prefs.notify = Notify::On;
    push(&mut app);
    assert_eq!(app.accounts[1].news.check, Check::Running);
    push(&mut app);
    assert_eq!(app.accounts[1].news.check, Check::Again);
    app.apply_new_mail_check(1, Ok(inbox(0)));
    assert_eq!(app.accounts[1].news.check, Check::Running, "read again");

    // This one fails: the server can't be reached.
    let result = app.bg_rx.recv().await.unwrap();
    assert!(matches!(result, BgResult::NewMailCheck { .. }));
    app.apply(result);
    assert_eq!(app.accounts[1].news.check, Check::Idle);
    assert!(app.status.starts_with("b: can't check"), "{}", app.status);
}

#[test]
fn a_check_of_the_account_switched_to_says_nothing() {
    let mut app = two_accounts();
    app.apply_new_mail_check(1, Ok(inbox(0)));
    app.active_account = 1;
    app.apply_new_mail_check(1, Ok(inbox(4)));
    assert_eq!(sent(&mut app), "");
}
