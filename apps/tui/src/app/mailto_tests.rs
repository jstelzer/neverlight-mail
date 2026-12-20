use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use neverlight_mail_core::mailto::parse;

use super::*;
use crate::app::test_support::{app, folder};

fn one() -> App {
    app(vec![("a", vec![folder("inbox", "Inbox", Some("inbox"))])])
}

fn link(app: &mut App, text: &str) {
    app.open_mailto(parse(text).expect("a link"));
    app.deliver_pending_mailto();
}

#[tokio::test]
async fn a_link_fills_compose_and_sends_nothing() {
    let mut app = one();
    link(
        &mut app,
        "mailto:b@example.com?cc=c@example.com&bcc=d@example.com&subject=Hi&body=one%0D%0Atwo&from=x@example.com",
    );
    let state = app.compose.as_ref().expect("compose");
    assert_eq!(state.to, "b@example.com");
    assert_eq!(state.cc, "c@example.com");
    assert_eq!(state.bcc, "d@example.com");
    assert_eq!(state.subject, "Hi");
    assert_eq!(state.body.lines(), ["one", "two"]);
    assert_eq!(state.active_field, ComposeField::Body);
    assert!(state.draft.id.is_none(), "prefilled isn't an edit");
    assert_eq!(state.draft.from, "", "the link never picks the sender");
    assert!(
        app.status.starts_with(
            "This mail link adds blind copies: d@example.com. \
                 Left out of the mail link: its from fields — Compose"
        ),
        "{}",
        app.status
    );
}

#[tokio::test]
async fn an_open_message_is_kept_and_the_link_waits() {
    let mut app = one();
    app.start_compose(ComposeMode::New);
    if let Some(state) = app.compose.as_mut() {
        state.to = "mine@example.com".into();
    }
    link(&mut app, "mailto:b@example.com");
    assert_eq!(
        app.compose.as_ref().map(|s| s.to.as_str()),
        Some("mine@example.com")
    );
    assert_eq!(
        app.status,
        "The mail link opens when you close this message"
    );

    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    app.deliver_pending_mailto();
    assert_eq!(
        app.compose.as_ref().map(|s| s.to.as_str()),
        Some("b@example.com")
    );
}

#[tokio::test]
async fn with_no_recipient_compose_starts_on_to() {
    let mut app = one();
    link(&mut app, "mailto:?subject=x");
    let state = app.compose.as_ref().expect("compose");
    assert_eq!(state.active_field, ComposeField::To);
}

#[tokio::test]
async fn a_followed_mail_link_opens_compose_here() {
    let mut app = one();
    assert_eq!(app.follow_link("MAILTO:b@example.com"), app.status);
    app.deliver_pending_mailto();
    assert_eq!(
        app.compose.as_ref().map(|s| s.to.as_str()),
        Some("b@example.com")
    );

    let mut app = one();
    assert_eq!(
        app.follow_link("mailto:b@example.com?subject=a%0Ab"),
        "Can't open the mail link: the link's subject has a control character"
    );
    assert!(app.follow_link("file:///etc/hosts").contains("file"));
    app.deliver_pending_mailto();
    assert!(app.compose.is_none());
}

#[tokio::test]
async fn bcc_sits_between_cc_and_subject_and_is_typed_into() {
    let mut app = one();
    app.start_compose(ComposeMode::New);
    let tab = KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE);
    app.handle_key(tab);
    app.handle_key(tab);
    assert_eq!(
        app.compose.as_ref().map(|s| s.active_field),
        Some(ComposeField::Bcc)
    );
    app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
    assert_eq!(app.compose.as_ref().map(|s| s.bcc.as_str()), Some("x"));
    app.handle_key(tab);
    assert_eq!(
        app.compose.as_ref().map(|s| s.active_field),
        Some(ComposeField::Subject)
    );
    app.handle_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
    assert_eq!(
        app.compose.as_ref().map(|s| s.active_field),
        Some(ComposeField::Bcc)
    );
}
