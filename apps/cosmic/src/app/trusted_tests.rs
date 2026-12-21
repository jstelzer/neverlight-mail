use cosmic::app::Core;
use neverlight_mail_core::config::LayoutConfig;
use neverlight_mail_core::models::MessageSummary;

use super::*;
use crate::app::ConversationEntry;

fn model() -> AppModel {
    AppModel::build(Core::default(), None, &LayoutConfig::default())
}

/// A loaded card in account `a` from `from`.
fn card(email_id: &str, from: &str) -> ConversationEntry {
    ConversationEntry {
        email_id: email_id.into(),
        summary: MessageSummary {
            account_id: "a".into(),
            email_id: email_id.into(),
            subject: "Sale".into(),
            from: from.into(),
            to: "me@example.com".into(),
            cc: String::new(),
            date: String::new(),
            is_read: true,
            is_starred: false,
            has_attachments: false,
            thread_id: Some("t1".into()),
            mailbox_ids: vec!["mb-1".into()],
            timestamp: 0,
            message_id: String::new(),
            in_reply_to: None,
            reply_to: None,
        },
        markdown_items: Vec::new(),
        plain_body: String::new(),
        attachments: Vec::new(),
        image_handles: Vec::new(),
        is_sent: false,
        loaded: true,
    }
}

#[test]
fn a_trust_is_the_accounts_own_and_asking_again_removes_it() {
    let mut app = model();
    let _ = app.set_trust(
        "a",
        "news@shop.example",
        Some(TrustLevel::OriginalAndRemote),
    );
    assert_eq!(
        trust::level_for(app.trust_list("a"), "Shop <News@Shop.Example>"),
        Some(TrustLevel::OriginalAndRemote)
    );
    assert!(app.trust_list("b").is_empty());
    let _ = app.set_trust("a", "news@shop.example", Some(TrustLevel::Original));
    assert_eq!(app.trust_list("a").len(), 1, "replaced, not added");
    let _ = app.set_trust("a", "news@shop.example", None);
    assert!(
        !app.prefs.trusted_senders.contains_key("a"),
        "an empty list isn't kept"
    );
}

#[test]
fn an_untrusted_senders_card_asks_for_nothing() {
    let mut app = model();
    app.conversation.push(card("M1", "news@shop.example"));
    let _ = app.request_inline("a", "M1");
    assert!(app.inline.get("a", "M1").is_none());
}

#[test]
fn only_the_latest_load_lands() {
    let mut app = model();
    let key = inline_key("a", "M1");
    app.inline
        .shown
        .insert(key.clone(), InlineOriginal::Loading(2));
    let _ = app.handle_trust(TrustMsg::Loaded {
        key: key.clone(),
        token: 1,
        inline: InlineOriginal::Asked("decided under an earlier trust".into()),
    });
    assert!(matches!(
        app.inline.get("a", "M1"),
        Some(InlineOriginal::Loading(2))
    ));
    let _ = app.handle_trust(TrustMsg::Loaded {
        key,
        token: 2,
        inline: InlineOriginal::Failed("no HTML".into()),
    });
    assert!(matches!(
        app.inline.get("a", "M1"),
        Some(InlineOriginal::Failed(_))
    ));
}

#[test]
fn show_as_text_holds_until_the_trust_changes() {
    let mut app = model();
    app.conversation.push(card("M1", "news@shop.example"));
    let _ = app.handle_trust(TrustMsg::AsText {
        account_id: "a".into(),
        email_id: "M1".into(),
    });
    assert!(matches!(
        app.inline.get("a", "M1"),
        Some(InlineOriginal::AsText)
    ));
    // A trust change decides the account's cards again: a load starts (or,
    // with no helper or connection here, fails and says why).
    let _ = app.set_trust("a", "news@shop.example", Some(TrustLevel::Original));
    assert!(matches!(
        app.inline.get("a", "M1"),
        Some(InlineOriginal::Loading(_) | InlineOriginal::Failed(_))
    ));
}

#[test]
fn a_closed_conversations_originals_are_dropped() {
    let mut app = model();
    app.conversation.push(card("M1", "news@shop.example"));
    app.inline
        .shown
        .insert(inline_key("a", "M1"), InlineOriginal::AsText);
    app.inline
        .shown
        .insert(inline_key("a", "M2"), InlineOriginal::AsText);
    app.prune_inline();
    assert!(app.inline.get("a", "M1").is_some());
    assert!(app.inline.get("a", "M2").is_none());
}

#[test]
fn replacing_or_dropping_a_cards_state_aborts_its_load() {
    let mut app = model();
    app.conversation.push(card("M1", "news@shop.example"));
    let (first, _) = AbortHandle::new_pair();
    let key = inline_key("a", "M1");
    app.inline.put(key.clone(), InlineOriginal::Loading(1));
    app.inline.loads.insert(key.clone(), first.clone());
    // Show as text: the load under way is aborted.
    let _ = app.handle_trust(TrustMsg::AsText {
        account_id: "a".into(),
        email_id: "M1".into(),
    });
    assert!(first.is_aborted());

    let (second, _) = AbortHandle::new_pair();
    app.inline.put(key.clone(), InlineOriginal::Loading(2));
    app.inline.loads.insert(key.clone(), second.clone());
    // The conversation changes: dropped, and aborted.
    app.conversation.clear();
    app.prune_inline();
    assert!(second.is_aborted());
    assert!(app.inline.loads.is_empty());

    let (third, _) = AbortHandle::new_pair();
    app.conversation.push(card("M1", "news@shop.example"));
    app.inline.put(key.clone(), InlineOriginal::Loading(3));
    app.inline.loads.insert(key.clone(), third.clone());
    // A trust change for the account: aborted before deciding again.
    let _ = app.set_trust("a", "news@shop.example", None);
    assert!(third.is_aborted());

    // A finished load's handle is let go, not aborted.
    let (done, _) = AbortHandle::new_pair();
    app.inline.put(key.clone(), InlineOriginal::Loading(4));
    app.inline.loads.insert(key.clone(), done.clone());
    let _ = app.handle_trust(TrustMsg::Loaded {
        key,
        token: 4,
        inline: InlineOriginal::AsText,
    });
    assert!(!done.is_aborted());
    assert!(app.inline.loads.is_empty());
}
