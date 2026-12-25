use super::*;
use crate::engine::config::AccountCapabilities;
use crate::engine::setup::form::{FieldId, SetupFields, SignsIn};

const URL: &str = "https://api.fastmail.com/jmap/session";

fn stored(auth: PasswordBackend, username: &str) -> FileAccountConfig {
    FileAccountConfig {
        id: "a".into(),
        label: "Mail".into(),
        jmap_url: URL.into(),
        username: username.into(),
        auth,
        email_addresses: vec!["me@example.com".into()],
        capabilities: AccountCapabilities::default(),
        history_sync: HistorySync::Off,
        server_identity: None,
    }
}

fn oauth() -> PasswordBackend {
    PasswordBackend::OAuth {
        issuer: "https://auth.example".into(),
        client_id: "c".into(),
        resource: URL.into(),
        token_endpoint: "https://auth.example/token".into(),
        scope: None,
        refresh_token_plaintext: None,
        tokens_carry_grant: false,
    }
}

fn edit(username: &str, token: &str) -> SetupModel {
    edit_as(SignsIn::Token, username, token)
}

fn edit_as(signs_in: SignsIn, username: &str, token: &str) -> SetupModel {
    let mut model = SetupModel::for_edit(
        "a".into(),
        SetupFields {
            label: "Mail".into(),
            jmap_url: URL.into(),
            username: username.into(),
            email: "me@example.com".into(),
            history_sync: HistorySync::Off,
            signs_in,
        },
    );
    model.token = token.into();
    model
}

#[test]
fn oauth_account_edits_without_username_or_token() {
    let existing = stored(oauth(), "");
    assert_eq!(edit("", "").validate_edit(&existing, URL, ""), None);
    let existing = stored(oauth(), "me");
    assert_eq!(edit("me", "").validate_edit(&existing, URL, "me"), None);
}

/// The browser sign-in decides who's signed in: an edit can't rename it
/// (#154), any more than move it to another server.
#[test]
fn oauth_account_refuses_a_new_username() {
    let existing = stored(oauth(), "me");
    let refused = edit("you", "").validate_edit(&existing, URL, "you");
    assert!(
        refused.as_deref().is_some_and(|e| e.contains("username")),
        "{refused:?}"
    );
}

/// What an edit shows editable: everything for a token account; only the
/// label and addresses for a browser one (#154).
#[test]
fn a_browser_account_edits_only_its_label_and_addresses() {
    assert_eq!(
        edit_as(SignsIn::Token, "me", "").editable_fields(),
        FieldId::FULL
    );
    let browser = edit_as(SignsIn::Browser, "me", "");
    assert_eq!(browser.editable_fields(), [FieldId::Label, FieldId::Email]);
    assert!(browser.is_readonly(FieldId::Username));
    assert!(browser.is_readonly(FieldId::JmapUrl));
    assert!(browser.is_readonly(FieldId::Token));
}

#[test]
fn oauth_account_refuses_a_token_or_a_new_server() {
    let existing = stored(oauth(), "");
    assert!(
        edit("", "fmu1-x")
            .validate_edit(&existing, URL, "")
            .is_some()
    );
    let other = "https://other.example/jmap/session";
    assert!(edit("", "").validate_edit(&existing, other, "").is_some());
}

#[test]
fn token_account_needs_a_username_and_a_token_for_new_credentials() {
    let existing = stored(PasswordBackend::Keyring, "me");
    assert_eq!(edit("me", "").validate_edit(&existing, URL, "me"), None);
    assert!(edit("", "").validate_edit(&existing, URL, "").is_some());
    assert!(
        edit("you", "")
            .validate_edit(&existing, URL, "you")
            .is_some()
    );
    assert_eq!(
        edit("you", "fmu1-x").validate_edit(&existing, URL, "you"),
        None
    );
}

#[test]
fn zero_history_sync_limit_is_refused() {
    let existing = stored(PasswordBackend::Keyring, "me");
    let mut model = edit("me", "");
    model.history_sync = HistorySync::On {
        max_per_mailbox: Some(0),
    };
    assert!(model.validate_edit(&existing, URL, "me").is_some());
}

/// Its drafts and outbox are the old server's mailbox's, even if the new
/// one uses the same account id.
#[test]
fn a_token_account_refuses_a_new_server() {
    let existing = stored(PasswordBackend::Keyring, "me");
    let other = "https://other.example/jmap/session";
    let refused = edit("me", "fmu1-x").validate_edit(&existing, other, "me");
    assert_eq!(refused.as_deref(), Some(OTHER_SERVER));
}
