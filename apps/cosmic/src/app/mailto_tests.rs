use cosmic::app::Core;
use neverlight_mail_core::config::{
    AccountCapabilities, AccountConfig, AuthMethod, HistorySync, LayoutConfig,
};

use super::*;
use crate::app::{AccountState, ComposePhase, Message};

fn app(accounts: usize) -> AppModel {
    let mut app = AppModel::build(Core::default(), None, &LayoutConfig::default());
    for i in 0..accounts {
        app.accounts.push(AccountState::new(AccountConfig {
            id: format!("a{i}"),
            label: format!("Account {i}"),
            jmap_url: String::new(),
            username: "me@example.com".into(),
            auth: AuthMethod::AppPassword {
                token: String::new(),
            },
            email_addresses: Vec::new(),
            capabilities: AccountCapabilities::default(),
            history_sync: HistorySync::Off,
        }));
    }
    app
}

/// What `update` does after each message.
fn link(app: &mut AppModel, text: &str) {
    app.open_mailto(text);
    app.deliver_pending_mailto();
}

#[test]
fn a_link_fills_compose_and_sends_nothing() {
    let mut app = app(1);
    link(
        &mut app,
        "mailto:b@example.com?cc=c@example.com&bcc=d@example.com&subject=Hi&body=one%0D%0Atwo&from=x@example.com",
    );
    assert_eq!(app.compose_phase, ComposePhase::Open);
    assert_eq!(app.compose_to, "b@example.com");
    assert_eq!(app.compose_draft.cc(), "c@example.com");
    assert_eq!(app.compose_draft.bcc(), "d@example.com");
    assert_eq!(app.compose_subject, "Hi");
    assert_eq!(app.compose_body.text().trim_end(), "one\ntwo");
    assert_eq!(app.compose_from, 0, "the link never picks the sender");
    assert_eq!(
        app.status_message,
        "This mail link adds blind copies: d@example.com. Left out of the mail link: its from fields"
    );
    assert!(app.pending_mailto.is_none());
}

#[test]
fn a_refused_link_says_why() {
    let mut app = app(1);
    link(
        &mut app,
        "mailto:a@example.com?subject=x%0ABcc:y@example.com",
    );
    assert_eq!(app.compose_phase, ComposePhase::Closed);
    assert_eq!(
        app.status_message,
        "Can't open the mail link: the link's subject has a control character"
    );
}

#[test]
fn an_open_message_is_kept_and_the_link_waits() {
    let mut app = app(1);
    app.open_new_compose();
    app.compose_to = "mine@example.com".into();
    link(&mut app, "mailto:b@example.com");
    assert_eq!(app.compose_to, "mine@example.com");
    assert_eq!(
        app.status_message,
        "The mail link opens when you close this message"
    );
    assert!(app.pending_mailto.is_some());

    let _ = cosmic::Application::update(&mut app, Message::ComposeCancel);
    assert_eq!(app.compose_phase, ComposePhase::Open);
    assert_eq!(app.compose_to, "b@example.com");
}

#[test]
fn a_dialog_holds_the_link() {
    let mut app = app(1);
    app.settings_dialog = SettingsDialog::Shown;
    link(&mut app, "mailto:b@example.com");
    assert_eq!(app.compose_phase, ComposePhase::Closed);
    app.settings_dialog = SettingsDialog::Hidden;
    app.deliver_pending_mailto();
    assert_eq!(app.compose_to, "b@example.com");
}

#[test]
fn with_no_account_the_link_is_dropped_and_says_so() {
    let mut app = app(0);
    link(&mut app, "mailto:b@example.com");
    assert_eq!(app.compose_phase, ComposePhase::Closed);
    assert!(app.pending_mailto.is_none());
    assert_eq!(
        app.status_message,
        "Can't open the mail link: there's no account to write from"
    );
}

#[test]
fn the_argument_is_the_link() {
    let flags = Flags::from_args(["mailto:b@example.com".to_string()].into_iter());
    let mut app = app(1);
    app.start_with(flags);
    app.deliver_pending_mailto();
    assert_eq!(app.compose_to, "b@example.com");
    assert!(Flags::from_args(std::iter::empty()).link.is_none());
}

#[test]
fn a_mail_link_in_a_message_opens_compose_here() {
    let mut app = app(1);
    app.follow_link("MAILTO:b@example.com");
    app.deliver_pending_mailto();
    assert_eq!(app.compose_to, "b@example.com");

    let mut app = self::app(1);
    app.follow_link("file:///etc/hosts");
    assert_eq!(app.compose_phase, ComposePhase::Closed);
    assert!(
        app.status_message.contains("file"),
        "{}",
        app.status_message
    );
}
