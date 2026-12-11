use serde_json::json;

use super::*;
use crate::client::{JmapClient, JmapError};
use crate::models::{MessageSummary, ThreadEmail, ThreadSummary};
use crate::session::JmapSession;
use crate::store::CacheHandle;
use crate::threads::{move_thread, set_thread_flag};

fn folder(id: &str, name: &str, rights: MailboxRights) -> Folder {
    Folder {
        name: name.into(),
        path: name.into(),
        unread_count: 0,
        total_count: 0,
        mailbox_id: id.into(),
        role: None,
        sort_order: 0,
        parent_id: None,
        rights,
    }
}

/// Read-only: may read, nothing else.
fn read_only() -> MailboxRights {
    MailboxRights::from_json(Some(&json!({
        "mayReadItems": true, "mayAddItems": false, "mayRemoveItems": false,
        "maySetSeen": false, "maySetKeywords": false, "mayCreateChild": false,
        "mayRename": false, "mayDelete": false, "maySubmit": false,
    })))
}

#[test]
fn rights_parse_each_property_and_default_to_allowed() {
    let rights = MailboxRights::from_json(Some(&json!({
        "mayReadItems": true, "mayAddItems": false, "maySetSeen": true,
    })));
    assert!(rights.may(Right::ReadItems));
    assert!(!rights.may(Right::AddItems));
    assert!(rights.may(Right::SetSeen));
    // Left out: allowed.
    assert!(rights.may(Right::RemoveItems));
    assert_eq!(MailboxRights::from_json(None), MailboxRights::ALL);
    let no_seen = MailboxRights::ALL.without(Right::SetSeen);
    assert!(!no_seen.may(Right::SetSeen) && no_seen.may(Right::SetKeywords));
    assert!(!read_only().may(Right::SetKeywords));
    assert!(read_only().may(Right::ReadItems));
}

#[test]
fn rights_round_trip_through_the_cache_form() {
    let rights = read_only();
    assert_eq!(MailboxRights::from_bits(Some(rights.bits())), rights);
    assert_eq!(MailboxRights::from_bits(None), MailboxRights::ALL);
}

#[test]
fn a_read_only_mailbox_refuses_flags_and_moves_out() {
    let folders = [
        folder("shared", "Team", read_only()),
        folder("inbox", "Inbox", MailboxRights::ALL),
    ];
    let err = check_flag(&folders, "shared", FlagOp::SetSeen(true)).unwrap_err();
    assert_eq!(
        err.to_string(),
        "You can't mark messages read or unread in Team"
    );
    let err = check_flag(&folders, "shared", FlagOp::SetFlagged(true)).unwrap_err();
    assert_eq!(err.right, Right::SetKeywords);
    let err = check_move(&folders, "shared", "inbox").unwrap_err();
    assert_eq!(
        err.to_string(),
        "You can't move or delete messages from Team"
    );
    let err = check_move(&folders, "inbox", "shared").unwrap_err();
    assert_eq!(err.to_string(), "You can't move messages into Team");

    assert_eq!(check_flag(&folders, "inbox", FlagOp::SetSeen(true)), Ok(()));
    // Unknown mailboxes are the server's to refuse.
    assert_eq!(check_move(&folders, "inbox", "elsewhere"), Ok(()));
}

/// One unread email, listed in `mailbox_id`.
fn unread_thread_in(account_id: &str, mailbox_id: &str) -> ThreadSummary {
    let latest = MessageSummary {
        account_id: account_id.into(),
        email_id: "e1".into(),
        subject: String::new(),
        from: String::new(),
        to: String::new(),
        cc: String::new(),
        date: String::new(),
        is_read: false,
        is_starred: false,
        has_attachments: false,
        thread_id: Some("t".into()),
        mailbox_ids: vec![mailbox_id.into()],
        context_mailbox_id: mailbox_id.into(),
        timestamp: 0,
        message_id: String::new(),
        in_reply_to: None,
        reply_to: None,
    };
    let mut thread = ThreadSummary::single(latest);
    thread.mailbox_emails = vec![ThreadEmail {
        email_id: "e1".into(),
        is_read: false,
        is_starred: false,
    }];
    thread
}

/// The thread actions refuse what the listed mailbox's rights don't
/// allow before touching the cache or the network: the client here is
/// offline, so reaching it would fail as a transport error instead.
#[tokio::test]
async fn actions_in_a_read_only_mailbox_are_refused_before_sending() {
    let cache = CacheHandle::open_in_memory().expect("cache");
    let read_only = MailboxRights::from_json(Some(&serde_json::json!({
        "maySetSeen": false, "maySetKeywords": false, "mayRemoveItems": false,
    })));
    let team = Folder {
        name: "Team".into(),
        path: "Team".into(),
        unread_count: 1,
        total_count: 1,
        mailbox_id: "team".into(),
        role: None,
        sort_order: 0,
        parent_id: None,
        rights: read_only,
    };
    cache
        .save_folders("a".into(), vec![team])
        .await
        .expect("folders");
    let thread = unread_thread_in("a", "team");
    let client = JmapClient::new(
        "not a url".into(),
        &JmapSession::for_test("not a url"),
        "Bearer x".into(),
    )
    .expect("client");

    let err = set_thread_flag(&client, &cache, &thread, FlagOp::SetSeen(true)).await;
    let Err(JmapError::NotAllowed(NotAllowed { right, mailbox })) = err else {
        panic!("{err:?}");
    };
    assert_eq!((right, mailbox.as_str()), (Right::SetSeen, "Team"));
    let err = move_thread(&client, &cache, &thread, "inbox").await;
    assert!(
        matches!(&err, Err(JmapError::NotAllowed(n)) if n.right == Right::RemoveItems),
        "{err:?}"
    );
}
