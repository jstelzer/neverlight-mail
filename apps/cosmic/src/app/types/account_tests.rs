use super::*;
use neverlight_mail_core::config::AccountConfig;

fn test_config() -> AccountConfig {
    AccountConfig {
        id: "test".into(),
        label: "Test".into(),
        jmap_url: "https://example.com/.well-known/jmap".into(),
        username: "user@example.com".into(),
        auth: neverlight_mail_core::config::AuthMethod::AppPassword {
            token: "tok".into(),
        },
        email_addresses: vec!["user@example.com".into()],
        capabilities: neverlight_mail_core::config::AccountCapabilities::default(),
        history_sync: neverlight_mail_core::config::HistorySync::Off,
    }
}

#[test]
fn backoff_escalates_with_attempts() {
    let mut acct = AccountState::new(test_config());
    assert_eq!(acct.reconnect_backoff().as_secs(), 5);
    acct.reconnect_attempts = 1;
    assert_eq!(acct.reconnect_backoff().as_secs(), 15);
    acct.reconnect_attempts = 2;
    assert_eq!(acct.reconnect_backoff().as_secs(), 30);
    acct.reconnect_attempts = 3;
    assert_eq!(acct.reconnect_backoff().as_secs(), 60);
    acct.reconnect_attempts = 100;
    assert_eq!(acct.reconnect_backoff().as_secs(), 60);
}

#[test]
fn backoff_resets_on_new_state() {
    let mut acct = AccountState::new(test_config());
    acct.reconnect_attempts = 5;
    assert_eq!(acct.reconnect_backoff().as_secs(), 60);
    acct.reconnect_attempts = 0;
    assert_eq!(acct.reconnect_backoff().as_secs(), 5);
}
