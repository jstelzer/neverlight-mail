//! Known values across the bridge, for the Swift boundary tests (#33).
//!
//! Most bridge calls need a live session, so Swift tests couldn't reach the
//! list types, most structs or the error cases. These return each one from
//! fixed core values through the same conversions the app uses, and echo
//! what Swift sends, so the tests can check every field in both directions
//! and Address Sanitizer can watch the ownership handoffs. In every build:
//! the bindings are committed and must not differ between debug and release.
//! The app never calls them.

use super::error::guarded;
use neverlight_mail_core::drafts::{Draft, DraftId, RespondsTo};
use neverlight_mail_core::models::{
    AttachmentData, Folder, MessageSummary, PageEnd, ThreadCursor, ThreadSummary,
};
use neverlight_mail_core::rights::{MailboxRights, Right};

use super::drafts::FfiResumedDraft;
use super::ffi::{
    FfiAccountInfo, FfiAccountSettings, FfiDiscarded, FfiDraft, FfiError, FfiOAuthCallback,
    FfiReplyScope,
};
use super::types::{
    FfiAccountList, FfiBodyResult, FfiFolderList, FfiMessageList, FfiSenders, FfiThreadList,
};

/// Non-ASCII on purpose: strings cross as UTF-8 byte lengths, not characters.
const UNICODE: &str = "Grüße 📬 — ünïcode";

fn folder(name: &str, mailbox_id: &str, role: Option<&str>, parent_id: Option<&str>) -> Folder {
    Folder {
        name: name.to_owned(),
        path: name.to_owned(),
        unread_count: 3,
        total_count: 42,
        mailbox_id: mailbox_id.to_owned(),
        role: role.map(str::to_owned),
        sort_order: 7,
        parent_id: parent_id.map(str::to_owned),
        rights: Default::default(),
    }
}

fn message(email_id: &str, subject: &str) -> MessageSummary {
    MessageSummary {
        account_id: "acct".to_owned(),
        email_id: email_id.to_owned(),
        subject: subject.to_owned(),
        from: "Alice <alice@example.test>".to_owned(),
        to: "bob@example.test".to_owned(),
        cc: String::new(),
        date: "2026-12-10".to_owned(),
        is_read: false,
        is_starred: true,
        has_attachments: true,
        thread_id: Some("t1".to_owned()),
        mailbox_ids: vec!["inbox".to_owned()],
        timestamp: 1_796_939_089,
        message_id: "m1@example.test".to_owned(),
        in_reply_to: None,
        reply_to: Some("replies@example.test".to_owned()),
    }
}

fn attachment() -> AttachmentData {
    AttachmentData {
        filename: "notes.txt".to_owned(),
        mime_type: "text/plain".to_owned(),
        // Every byte value, NUL included: bytes cross as bytes.
        data: (0..=255).collect(),
    }
}

/// The From list's order through core: the address last sent from first,
/// then Send as; the non-ASCII sample shows strings cross as UTF-8.
pub fn ffi_fixture_senders() -> FfiSenders {
    use neverlight_mail_core::submit::ordered_senders;
    let configured = ["me@example.com".to_owned(), UNICODE_SENDER.to_owned()];
    FfiSenders::new(ordered_senders(
        &[UNICODE_SENDER.to_owned()],
        &configured,
        &[],
        &[],
    ))
}

const UNICODE_SENDER: &str = "grüße@example.com";

/// Two folders: one with a role and no parent, one the other way round.
pub fn ffi_fixture_folders() -> FfiFolderList {
    FfiFolderList::new(vec![
        folder("Inbox", "inbox", Some("inbox"), None),
        Folder {
            // Read-only, as a shared mailbox can be (#103).
            rights: [
                Right::SetSeen,
                Right::SetKeywords,
                Right::AddItems,
                Right::RemoveItems,
            ]
            .into_iter()
            .fold(MailboxRights::ALL, MailboxRights::without),
            ..folder(UNICODE, "child", None, Some("inbox"))
        },
    ])
}

/// Two messages; the second's subject is the Unicode sample.
pub fn ffi_fixture_messages() -> FfiMessageList {
    FfiMessageList::new(
        vec![message("e1", "Hello"), message("e2", UNICODE)],
        "inbox".to_owned(),
    )
}

/// One thread row, with more to come.
pub fn ffi_fixture_threads() -> FfiThreadList {
    let thread = ThreadSummary {
        account_id: "acct".to_owned(),
        thread_id: "t1".to_owned(),
        mailbox_id: "inbox".to_owned(),
        latest: message("e1", "Hello"),
        message_count: 5,
        unread_count: 2,
        is_starred: true,
        has_attachments: false,
        participants: vec!["Alice".to_owned(), "Bob".to_owned()],
        mailbox_emails: Vec::new(),
    };
    let next = ThreadCursor {
        latest_ts: 1_796_939_089,
        thread_id: "t1".to_owned(),
    };
    FfiThreadList::new(vec![thread], PageEnd::More(next))
}

pub fn ffi_fixture_accounts() -> FfiAccountList {
    FfiAccountList::new(vec![FfiAccountInfo {
        id: "acct".to_owned(),
        label: UNICODE.to_owned(),
        jmap_url: "https://jmap.example.test/.well-known/jmap".to_owned(),
        username: "alice".to_owned(),
        email: "alice@example.test".to_owned(),
    }])
}

/// A body with one attachment holding every byte value.
pub fn ffi_fixture_body() -> FfiBodyResult {
    FfiBodyResult::new(
        format!("# {UNICODE}\n\nBody"),
        format!("{UNICODE}\n\nBody"),
        vec![attachment()],
    )
}

pub fn ffi_fixture_resumed_draft() -> FfiResumedDraft {
    let draft = Draft {
        id: DraftId("d1".to_owned()),
        account_id: "acct".to_owned(),
        from: "alice@example.test".to_owned(),
        to: "Bob <bob@example.test>, jo".to_owned(),
        cc: String::new(),
        bcc: "Carol <carol@example.test>".to_owned(),
        subject: UNICODE.to_owned(),
        body: "First line\nSecond line".to_owned(),
        in_reply_to: Some("parent@example.test".to_owned()),
        references: None,
        responds_to: Some(RespondsTo::Reply {
            email_id: "M1".to_owned(),
        }),
    };
    FfiResumedDraft::new(draft, vec![attachment()])
}

/// How many error cases `ffi_fixture_error` has.
pub fn ffi_fixture_error_count() -> u32 {
    8
}

/// Fail with error case `index`, in FfiError's declaration order; past the
/// last, succeed.
pub fn ffi_fixture_error(index: u32) -> Result<(), FfiError> {
    let message = format!("case {index}: {UNICODE}");
    Err(match index {
        0 => FfiError::NeedsSetup,
        1 => FfiError::TokenNeeded {
            account_id: "acct".to_owned(),
            username: "alice".to_owned(),
            jmap_url: "https://jmap.example.test".to_owned(),
        },
        2 => FfiError::OAuthReauth {
            account_id: "acct".to_owned(),
        },
        3 => FfiError::Reconnect { message },
        4 => FfiError::RetryLater { message },
        5 => FfiError::Resync { message },
        6 => FfiError::Failed { message },
        7 => FfiError::NeedsCredentials { message },
        _ => return Ok(()),
    })
}

pub fn ffi_fixture_echo_string(value: String) -> String {
    value
}

pub fn ffi_fixture_echo_bytes(value: Vec<u8>) -> Vec<u8> {
    value
}

pub fn ffi_fixture_echo_draft(value: FfiDraft) -> FfiDraft {
    value
}

pub fn ffi_fixture_echo_settings(value: FfiAccountSettings) -> FfiAccountSettings {
    value
}

pub fn ffi_fixture_echo_callback(value: FfiOAuthCallback) -> FfiOAuthCallback {
    value
}

pub fn ffi_fixture_echo_discarded(value: FfiDiscarded) -> FfiDiscarded {
    value
}

pub fn ffi_fixture_echo_scope(value: FfiReplyScope) -> FfiReplyScope {
    value
}

/// One outbox message in each state (#11).
/// An auto-reply that's on, with no dates: its summary is "replying".
pub fn ffi_fixture_vacation() -> super::FfiVacation {
    use neverlight_mail_core::vacation::{AutoReply, VacationResponse};
    super::FfiVacation::new(Some(VacationResponse {
        reply: AutoReply::On,
        from: None,
        until: None,
        subject: Some(UNICODE.to_owned()),
        text: format!("{UNICODE}\nBack soon."),
    }))
}

pub fn ffi_fixture_outbox() -> super::FfiOutboxList {
    use neverlight_mail_core::drafts::{OutboxItem, SendState};
    let item = |id: &str, state| OutboxItem {
        id: DraftId(id.to_owned()),
        account_id: "acct".to_owned(),
        to: "Bob <bob@example.test>".to_owned(),
        subject: UNICODE.to_owned(),
        queued_at: 1_796_939_000_000,
        state,
    };
    super::FfiOutboxList::new(vec![
        item(
            "q1",
            SendState::Queued {
                attempts: 2,
                next_attempt_at: 1_796_939_060_000,
                last_error: Some("offline".to_owned()),
            },
        ),
        item(
            "s1",
            SendState::Sending {
                since: 1_796_939_001_000,
            },
        ),
        item(
            "f1",
            SendState::Failed {
                attempts: 1,
                error: "No sending identity".to_owned(),
            },
        ),
    ])
}

pub fn ffi_fixture_echo_drained(value: super::FfiDrained) -> super::FfiDrained {
    value
}

pub fn ffi_fixture_echo_unqueued(value: super::FfiUnqueued) -> super::FfiUnqueued {
    value
}

/// Masked addresses in each state: one with a site, one with a note only,
/// one with neither (#177).
pub fn ffi_fixture_masked_emails() -> super::FfiMaskedList {
    use neverlight_mail_core::masked_email::{MaskedEmail, MaskedState};
    let masked = |id: &str, state, for_domain: Option<&str>, description: &str| MaskedEmail {
        id: id.to_owned(),
        email: format!("{id}@fastmail.example"),
        state,
        for_domain: for_domain.map(str::to_owned),
        description: description.to_owned(),
        created_by: String::new(),
        created_at: None,
        last_message_at: None,
    };
    super::FfiMaskedList::new(vec![
        masked(
            "shop",
            MaskedState::Enabled,
            Some("https://shop.example"),
            UNICODE,
        ),
        masked("note", MaskedState::Disabled, None, UNICODE),
        masked("bare", MaskedState::Deleted, None, ""),
        masked("new", MaskedState::Pending, Some("https://new.example"), ""),
    ])
}

/// What an address is for after an edit (#250): an `http://` site, kept
/// whole to edit, and a note.
pub fn ffi_fixture_masked_purpose() -> super::declarations::FfiMaskedPurpose {
    use neverlight_mail_core::masked_email::Purpose;
    let purpose = Purpose::typed("http://intranet.example:8080/x", UNICODE).expect("a site");
    super::masked_email::ffi_purpose(&purpose)
}

/// Contacts: named, with a name core quotes, and unnamed (#179).
pub fn ffi_fixture_contacts() -> super::FfiContactList {
    use neverlight_mail_core::contacts::Contact;
    let contact = |name: &str, email: &str| Contact {
        name: name.to_owned(),
        email: email.to_owned(),
    };
    super::FfiContactList::new(vec![
        contact("Ada Lovelace", "ada@example.com"),
        contact(UNICODE, "grusse@example.com"),
        contact("", "nameless@example.com"),
    ])
}

/// The original HTML (#35): HTML naming two parts, a message without HTML,
/// and HTML that can't be prepared.
pub fn ffi_fixture_original() -> super::FfiOriginal {
    use neverlight_mail_core::email::{InlinePart, Original, OriginalBody};
    let part = |id: &str, mime: &str, data: &[u8]| InlinePart {
        content_id: id.to_owned(),
        mime_type: mime.to_owned(),
        data: data.to_vec(),
    };
    super::FfiOriginal::new(OriginalBody::Html(Original {
        html: format!(
            r#"<p>{UNICODE}</p><img src="cid:logo@shop.example"><img src="cid:{UNICODE}">"#
        ),
        parts: vec![
            part("logo@shop.example", "image/png", &[0x89, b'P', b'N', b'G']),
            part(UNICODE, "image/gif", b"GIF89a"),
        ],
        links: vec![],
        from: vec![],
        dmarc: neverlight_mail_core::trust::Dmarc::Missing,
    }))
}

pub fn ffi_fixture_original_from_shop() -> super::FfiOriginal {
    use neverlight_mail_core::email::{Original, OriginalBody};
    super::FfiOriginal::new(OriginalBody::Html(Original {
        html: "<p>Sale</p>".into(),
        parts: vec![],
        links: vec![],
        from: vec!["news@shop.example".into()],
        dmarc: neverlight_mail_core::trust::Dmarc::Pass {
            domain: "shop.example".into(),
        },
    }))
}

pub fn ffi_fixture_original_no_html() -> super::FfiOriginal {
    super::FfiOriginal::new(neverlight_mail_core::email::OriginalBody::NoHtml)
}

pub fn ffi_fixture_original_unshowable() -> super::FfiOriginal {
    super::FfiOriginal::new(neverlight_mail_core::email::OriginalBody::Unshowable(
        "the message's HTML nests <noscript> too deeply".to_owned(),
    ))
}

/// A search's rows (#222): two cached, a server's hit with snippets and
/// another page, another account's server failed.
pub fn ffi_fixture_search() -> super::FfiSearch {
    use neverlight_mail_core::email::{SearchFrom, SearchHit, SearchPage, Snippet, SnippetPart};
    use neverlight_mail_core::error::Recovery;
    use neverlight_mail_core::search::{Results, SearchOrder, SearchQuery};

    let at = |email_id: &str, thread: &str, timestamp: i64| MessageSummary {
        thread_id: Some(thread.to_owned()),
        timestamp,
        ..message(email_id, UNICODE)
    };
    let mut results = Results::new(
        SearchOrder::Newest,
        vec![at("e2", "t2", 200), at("e1", "t1", 100)],
    );
    results.asking("acct");
    results.asking("other");
    results.server_page(
        "acct",
        SearchPage {
            hits: vec![SearchHit {
                email: at("e3", "t3", 300),
                snippet: Some(Snippet {
                    subject: Some(vec![
                        SnippetPart::Text("the ".to_owned()),
                        SnippetPart::Match(UNICODE.to_owned()),
                    ]),
                    preview: Some(vec![SnippetPart::Match("key".to_owned())]),
                }),
            }],
            total: None,
            next: Some(SearchFrom::Start(SearchOrder::Newest)),
        },
    );
    results.server_failed("other", Recovery::NeedsCredentials);
    super::FfiSearch::new(
        SearchQuery::parse("in:all key"),
        SearchOrder::Newest,
        "acct".to_owned(),
        results,
        Some("keys".to_owned()),
    )
}

/// Panics, as a bug in an async call would.
pub async fn ffi_fixture_async_panic() -> Result<u32, FfiError> {
    guarded(async move {
        panic!("a bug in an async call");
    })
    .await
}

/// Core's `Subscribed` in `state`, through the real conversion (#311).
pub fn ffi_fixture_subscribed(
    state: super::declarations::FfiSubscriptionState,
) -> super::declarations::FfiSubscribed {
    use super::declarations::FfiSubscriptionState;
    use neverlight_mail_core::push_subscription::Subscribed;
    let id = "sub-1".to_owned();
    match state {
        FfiSubscriptionState::Verified => Subscribed::Verified { id },
        FfiSubscriptionState::AwaitsVerification => Subscribed::AwaitsVerification { id },
    }
    .into()
}

/// A push target through core's `PushTarget` and back.
pub fn ffi_fixture_echo_push_target(
    value: super::declarations::FfiPushTarget,
) -> super::declarations::FfiPushTarget {
    let target = neverlight_mail_core::push_subscription::PushTarget::from(value);
    super::declarations::FfiPushTarget {
        device_client_id: target.device_client_id,
        url: target.url,
        p256dh: target.p256dh,
        auth: target.auth,
    }
}

/// Three subscriptions (#366): this install's, expiring; another with a
/// Unicode device id; one for every type, with no host.
pub fn ffi_fixture_subscription_list() -> super::push_subscription::FfiSubscriptionList {
    use neverlight_mail_core::push_subscription::Listed;
    let listed = |id: &str, device: &str, host: &str, expires: Option<&str>, types| Listed {
        id: id.into(),
        device_client_id: device.into(),
        host: host.into(),
        expires: expires.map(|t| t.parse().expect("fixture timestamp")),
        types,
    };
    super::push_subscription::FfiSubscriptionList::new(vec![
        listed(
            "s1",
            "neverlight-ios-1",
            "apn.example",
            Some("2026-12-25T00:00:00Z"),
            Some(vec!["EmailDelivery".into()]),
        ),
        listed(
            "s2",
            UNICODE,
            "relay.example:8443",
            None,
            Some(vec!["EmailDelivery".into(), "Mailbox".into()]),
        ),
        listed("s3", "other", "", None, None),
    ])
}

pub fn ffi_fixture_echo_unsubscribed(
    value: super::declarations::FfiUnsubscribed,
) -> super::declarations::FfiUnsubscribed {
    value
}
