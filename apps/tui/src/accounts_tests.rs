use super::*;
use neverlight_mail_core::config::{AccountCapabilities, AuthBackend, HistorySync};
use neverlight_mail_core::drafts::{Draft, DraftId};

fn account(id: &str) -> FileAccountConfig {
    FileAccountConfig {
        id: id.into(),
        label: id.into(),
        jmap_url: "https://mail.example/jmap/session".into(),
        username: format!("{id}@mail.example"),
        auth: AuthBackend::Keyring,
        email_addresses: Vec::new(),
        capabilities: AccountCapabilities::default(),
        history_sync: HistorySync::Off,
        server_identity: None,
    }
}

#[test]
fn a_number_picks_the_account_listed_under_it() {
    let accounts = [account("a"), account("b")];
    assert_eq!(pick(&accounts, "2").unwrap().id, "b");
    for none in ["0", "3", "b", "-1", ""] {
        assert!(pick(&accounts, none).is_err(), "{none}");
    }
}

#[test]
fn only_a_sign_in_question_takes_enter_as_yes() {
    assert!(yes(""));
    assert!(yes("y"));
    assert!(!yes("n"));
}

fn draft() -> Draft {
    Draft {
        id: DraftId::new(),
        account_id: "a".into(),
        from: "a@mail.example".into(),
        to: "bob@mail.example".into(),
        cc: String::new(),
        bcc: String::new(),
        subject: "Lunch".into(),
        body: "Noon?".into(),
        in_reply_to: None,
        references: None,
        responds_to: None,
    }
}

#[tokio::test]
async fn a_removal_says_what_exists_only_here() {
    let cache = CacheHandle::open_in_memory().unwrap();
    let nothing = OnlyHere::of(&cache, "a").await.unwrap();
    assert_eq!(nothing.warning(), None);

    let queued = draft();
    for draft in [draft(), draft(), queued.clone()] {
        cache.save_draft(draft).await.unwrap();
    }
    outbox::queue(&cache, &queued.id).await.unwrap();

    let lost = OnlyHere::of(&cache, "a").await.unwrap();
    assert_eq!(
        lost.warning().unwrap(),
        "Only on this machine, and lost with it: 1 unsent message and 2 drafts."
    );
    let other = OnlyHere::of(&cache, "b").await.unwrap();
    assert_eq!(other.warning(), None, "another account's");
}
