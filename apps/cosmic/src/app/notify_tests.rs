use cosmic::app::Core;
use neverlight_mail_core::config::{
    AccountCapabilities, AccountConfig, AuthMethod, ClientPrefs, HistorySync, LayoutConfig,
};

use super::*;
use crate::app::AccountState;

fn inbox(unread: u32) -> Vec<Folder> {
    vec![Folder {
        name: "Inbox".into(),
        path: "INBOX".into(),
        unread_count: unread,
        total_count: 10,
        mailbox_id: "mb-1".into(),
        role: Some("inbox".into()),
        sort_order: 0,
        parent_id: None,
        rights: Default::default(),
    }]
}

/// Account "Work" with one unread message in its inbox.
fn model(notify: Notify) -> AppModel {
    let mut app = AppModel::build(Core::default(), None, &LayoutConfig::default());
    app.prefs = ClientPrefs {
        notify,
        ..ClientPrefs::default()
    };
    let mut account = AccountState::new(AccountConfig {
        id: "a".into(),
        label: "Work".into(),
        jmap_url: String::new(),
        username: "me@example.com".into(),
        auth: AuthMethod::AppPassword {
            token: String::new(),
        },
        email_addresses: Vec::new(),
        capabilities: AccountCapabilities::default(),
        history_sync: HistorySync::Off,
    });
    account.folders = inbox(1);
    app.accounts.push(account);
    app
}

#[test]
fn off_by_default_and_off_announces_nothing() {
    assert_eq!(ClientPrefs::default().notify, Notify::Off);
    assert_eq!(model(Notify::Off).new_mail_notice(0, &inbox(3)), None);
}

#[test]
fn the_notice_is_the_account_and_a_count() {
    let mut app = model(Notify::On);
    assert_eq!(app.new_mail_notice(0, &inbox(1)), None);
    assert_eq!(
        app.new_mail_notice(0, &inbox(3)),
        Some(("Work".into(), "New mail: 2 messages in Inbox".into()))
    );
}

#[test]
fn a_notice_that_failed_is_shown() {
    let mut app = model(Notify::On);
    app.notice_sent(Err("no service".into()));
    assert!(
        app.status_message.contains("no service"),
        "{}",
        app.status_message
    );
}
