//! Who an account is, against real config files.

use super::*;
use crate::engine::config::{AccountCapabilities, HistorySync};
use crate::engine::error::Recovery;

const URL: &str = "https://api.fastmail.com/jmap/session";

fn existing(username: &str, identity: Option<ServerIdentity>) -> FileAccountConfig {
    FileAccountConfig {
        id: "a".into(),
        label: "Mail".into(),
        jmap_url: URL.into(),
        username: username.into(),
        auth: AuthBackend::Keyring,
        email_addresses: Vec::new(),
        capabilities: AccountCapabilities::default(),
        history_sync: HistorySync::Off,
        server_identity: identity,
    }
}

fn identity(username: &str, account_id: &str) -> ServerIdentity {
    ServerIdentity {
        username: username.into(),
        account_id: account_id.into(),
    }
}

fn new<'a>(url: &'a str, username: &'a str, id: Option<&'a ServerIdentity>) -> NewAccount<'a> {
    NewAccount {
        jmap_url: url,
        username,
        identity: id,
    }
}

#[test]
fn the_same_jmap_account_is_refused_whatever_was_typed() {
    let me = identity("me@fastmail.com", "u1");
    let accounts = [existing("", Some(me.clone()))];
    let err = ensure_new(&accounts, &new(URL, "someone else", Some(&me))).unwrap_err();
    assert!(err.contains("\u{201c}Mail\u{201d}"), "{err}");
}

#[test]
fn another_jmap_account_on_the_same_server_is_new() {
    let accounts = [existing(
        "me@fastmail.com",
        Some(identity("me@fastmail.com", "u1")),
    )];
    let other = identity("me@fastmail.com", "u2");
    assert!(ensure_new(&accounts, &new(URL, "me@fastmail.com", Some(&other))).is_ok());
}

#[test]
fn without_identities_any_known_username_matches_ignoring_case() {
    // #26: the old entry had no username but a recorded identity.
    let accounts = [existing("", Some(identity("Me@Fastmail.com", "u1")))];
    assert!(ensure_new(&accounts, &new(URL, " me@fastmail.com ", None)).is_err());

    let accounts = [existing("me@fastmail.com", None)];
    assert!(ensure_new(&accounts, &new(URL, "ME@fastmail.com", None)).is_err());
    let me = identity("me@fastmail.com", "u1");
    assert!(ensure_new(&accounts, &new(URL, "", Some(&me))).is_err());
}

#[test]
fn empty_usernames_never_match() {
    let accounts = [existing("", None)];
    assert!(ensure_new(&accounts, &new(URL, "", None)).is_ok());
}

#[test]
fn the_server_is_compared_normalized() {
    let accounts = [existing("me@fastmail.com", None)];
    for url in [
        "https://API.fastmail.com/jmap/session/",
        "https://api.fastmail.com:443/jmap/session",
        " https://api.fastmail.com/jmap/session ",
    ] {
        assert!(
            ensure_new(&accounts, &new(url, "me@fastmail.com", None)).is_err(),
            "{url}"
        );
    }
    let elsewhere = "https://mail.example.com/jmap/session";
    assert!(ensure_new(&accounts, &new(elsewhere, "me@fastmail.com", None)).is_ok());
}

fn browser(username: &str, identity: Option<ServerIdentity>) -> FileAccountConfig {
    FileAccountConfig {
        auth: AuthBackend::OAuth {
            issuer: "https://auth.example".into(),
            client_id: "c".into(),
            resource: URL.into(),
            token_endpoint: "https://auth.example/token".into(),
            scope: None,
            refresh_token_plaintext: None,
            tokens_carry_grant: false,
        },
        ..existing(username, identity)
    }
}

#[test]
fn a_sign_in_must_open_the_accounts_own_mailbox() {
    let (alice, bob) = (identity("alice@x", "u1"), identity("bob@x", "u2"));
    // However it signs in, and whatever the username says.
    for account in [
        existing("bob@x", Some(alice.clone())),
        browser("bob@x", Some(alice.clone())),
    ] {
        let refused = ensure_same(&account, &bob).unwrap_err();
        assert_eq!(refused.expected, "alice@x");
        assert_eq!(refused.opened, "bob@x");
        assert!(ensure_same(&account, &identity("new-name@x", "u1")).is_ok());
    }
}

#[test]
fn an_entry_without_an_identity_goes_by_what_the_server_called_it() {
    let bob = identity("bob@x", "u2");
    assert_eq!(ensure_same(&browser("Bob@x", None), &bob), Ok(Known::Same));
    assert!(ensure_same(&browser("alice@x", None), &bob).is_err());
    // Nothing to compare, or typed, which can be edited to match.
    for account in [
        browser("", None),
        existing("bob", None),
        existing("bob@x", None),
    ] {
        assert_eq!(ensure_same(&account, &bob), Ok(Known::Unconfirmed));
    }
}

/// A config directory with one account, `a`.
fn config_with(name: &str, account: FileAccountConfig) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("nlm-settle-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let config = MultiAccountFileConfig {
        accounts: vec![account],
    };
    config.create_in(&dir).expect("config");
    dir
}

fn saved(dir: &Path) -> Option<ServerIdentity> {
    let config = MultiAccountFileConfig::load_in(dir).expect("read");
    config.expect("config").accounts[0].server_identity.clone()
}

#[test]
fn a_connect_records_an_identity_but_never_replaces_the_mailbox() {
    let dir = config_with("record", browser("alice@x", None));
    let alice = identity("alice@x", "u1");

    settle(&dir, "a", URL, &alice).expect("first connect");
    assert_eq!(saved(&dir), Some(alice));
    let renamed = identity("alice2@x", "u1");
    settle(&dir, "a", URL, &renamed).expect("renamed");
    assert_eq!(saved(&dir), Some(renamed.clone()));

    let refused = settle(&dir, "a", URL, &identity("bob@x", "u2")).unwrap_err();
    assert!(matches!(refused, ConnectError::OtherMailbox(_)));
    assert_eq!(refused.recovery(), Recovery::NeedsCredentials);
    assert_eq!(saved(&dir), Some(renamed), "still the same mailbox");

    std::fs::write(dir.join("config.json"), "{").expect("damage");
    let unread = settle(&dir, "a", URL, &identity("alice@x", "u1")).unwrap_err();
    assert_eq!(
        unread.recovery(),
        Recovery::RetryLater,
        "not connected unchecked, but tried again"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_late_connect_of_a_removed_or_moved_account_is_refused() {
    let alice = identity("alice@x", "u1");
    let dir = config_with("late", existing("alice@x", Some(alice.clone())));
    let removed = settle(&dir, "gone", URL, &alice).unwrap_err();
    assert!(matches!(removed, ConnectError::Removed));
    // Another server, using the same account id.
    let other = "https://other.example/jmap/session";
    let moved = settle(&dir, "a", other, &alice).unwrap_err();
    assert!(matches!(moved, ConnectError::Unchecked(_)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// With nothing on record, the next connect would have nothing to check.
#[test]
fn a_first_identity_that_cant_be_recorded_stops_the_connect() {
    let dir = config_with("unwritten", browser("alice@x", None));
    std::fs::create_dir(dir.join("config.tmp")).expect("block");
    let alice = identity("alice@x", "u1");
    let unrecorded = settle(&dir, "a", URL, &alice).unwrap_err();
    assert!(matches!(unrecorded, ConnectError::Unchecked(_)));
    assert_eq!(saved(&dir), None);

    std::fs::remove_dir(dir.join("config.tmp")).expect("unblock");
    settle(&dir, "a", URL, &alice).expect("recorded");
    std::fs::create_dir(dir.join("config.tmp")).expect("block");
    settle(&dir, "a", URL, &identity("alice2@x", "u1")).expect("only a new name");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_mailbox_nothing_can_tell_by_waits_for_the_user() {
    let account = FileAccountConfig {
        id: "to-confirm".into(),
        ..existing("bob", None)
    };
    let dir = config_with("confirm", account);
    let bob = identity("bob@x", "u2");
    for _ in 0..2 {
        let asks = settle(&dir, "to-confirm", URL, &bob).unwrap_err();
        assert!(matches!(asks, ConnectError::Unconfirmed(_)));
        assert_eq!(saved(&dir), None, "cancelled: asked again");
    }

    let ask = to_confirm("to-confirm").expect("asked");
    assert!(ask.question().contains("bob@x"), "{}", ask.question());
    ask.confirm_in(&dir).expect("confirmed");

    assert_eq!(to_confirm("to-confirm"), None);
    settle(&dir, "to-confirm", URL, &bob).expect("goes on");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two mailboxes the server calls the same: the question reads the same, and
/// a yes to the first is no answer about the second.
#[test]
fn an_answer_counts_only_for_the_mailbox_it_was_about() {
    let account = FileAccountConfig {
        id: "to-confirm-twice".into(),
        ..existing("bob@x", None)
    };
    let dir = config_with("confirm-twice", account);
    let (first, second) = (identity("bob@x", "u2"), identity("bob@x", "u3"));
    let ask = |who: &ServerIdentity| {
        settle(&dir, "to-confirm-twice", URL, who).unwrap_err();
        to_confirm("to-confirm-twice").expect("asked")
    };
    let shown = ask(&first);
    let again = ask(&first);
    assert_eq!(shown.confirmation_id(), again.confirmation_id());
    let later = ask(&second);
    assert_eq!(shown.question(), later.question());

    let confirm =
        |ask: &Unconfirmed| confirm_mailbox_in(&dir, "to-confirm-twice", &ask.confirmation_id());
    confirm(&shown).expect_err("superseded");
    assert_eq!(saved(&dir), None);
    confirm(&later).expect("the one asked now");
    assert_eq!(saved(&dir), Some(second));
    let _ = std::fs::remove_dir_all(&dir);
}
