use neverlight_mail_core::config::OriginalPlace;
use neverlight_mail_core::trust::TrustedSender;

use super::*;
use crate::app::ConversationEmail;
use crate::app::original::view_for;
use crate::app::test_support::{app, email};

/// An app with a conversation open whose newest message is `id`, from
/// bob@example.com, in account "a".
fn reading(id: &str) -> App {
    let mut app = app(vec![("a", Vec::new())]);
    app.conversation = vec![ConversationEmail {
        summary: email("a", id, "t", "mb", 1),
        body: String::new(),
        attachments: Vec::new(),
    }];
    app
}

fn trusting(app: &mut App, level: TrustLevel) {
    app.prefs.trusted_senders.insert(
        "a".into(),
        vec![TrustedSender {
            address: "bob@example.com".into(),
            level,
        }],
    );
}

#[test]
fn the_panel_puts_the_newest_sender_on_top_unless_listed() {
    let mut app = reading("e1");
    app.open_trust_panel();
    let panel = app.trusted.panel.as_ref().expect("open");
    assert_eq!(panel.rows, vec![("bob@example.com".into(), None)]);
    assert_eq!(panel.selected, 0);

    let mut app = reading("e1");
    app.prefs.trusted_senders.insert(
        "a".into(),
        vec![
            TrustedSender {
                address: "amy@example.com".into(),
                level: TrustLevel::Original,
            },
            TrustedSender {
                address: "bob@example.com".into(),
                level: TrustLevel::OriginalAndRemote,
            },
        ],
    );
    app.open_trust_panel();
    let panel = app.trusted.panel.as_ref().expect("open");
    assert_eq!(panel.rows.len(), 2);
    assert_eq!(panel.selected, 1, "the listed sender is selected");
}

fn listed(app: &App) -> Option<Vec<TrustLevel>> {
    app.prefs
        .trusted_senders
        .get("a")
        .map(|l| l.iter().map(|t| t.level).collect())
}

#[test]
fn enter_steps_the_row_and_closing_applies_it() {
    let mut app = reading("e1");
    app.open_trust_panel();
    assert_eq!(
        app.step_selected(),
        Some(("bob@example.com".into(), Some(TrustLevel::Original)))
    );
    assert_eq!(listed(&app), None, "nothing applies while it's open");
    assert_eq!(app.apply_trust_panel(), Applied::Changed);
    assert!(app.trusted.panel.is_none());
    assert_eq!(listed(&app), Some(vec![TrustLevel::Original]));

    app.open_trust_panel();
    app.step_selected();
    app.step_selected();
    assert_eq!(app.apply_trust_panel(), Applied::Changed);
    assert_eq!(listed(&app), None, "an emptied account is dropped");

    app.open_trust_panel();
    assert_eq!(app.apply_trust_panel(), Applied::Unchanged);
}

#[test]
fn lowering_a_trust_never_passes_through_remote_content() {
    let mut app = reading("e1");
    trusting(&mut app, TrustLevel::Original);
    app.open_trust_panel();
    // Original steps to remote content, then to asking.
    assert_eq!(
        app.step_selected().map(|(_, l)| l),
        Some(Some(TrustLevel::OriginalAndRemote))
    );
    assert_eq!(listed(&app), Some(vec![TrustLevel::Original]));
    assert!(app.original.is_none(), "nothing shown on the way");
    app.step_selected();
    app.apply_trust_panel();
    assert_eq!(listed(&app), None);
}

#[test]
fn closing_or_leaving_the_conversation_stops_its_trusted_original() {
    let mut app = reading("e1");
    app.original = Some(view_for("e1", Origin::Trusted, OriginalPlace::Inline));
    app.close_conversation();
    assert!(app.original.is_none());

    let mut app = reading("e1");
    app.original = Some(view_for("e1", Origin::Asked, OriginalPlace::Inline));
    app.close_conversation();
    assert!(app.original.is_some(), "O's stays, as before");
}

#[test]
fn a_trusted_sender_where_inline_isnt_offered_is_said_once() {
    let mut app = reading("e1");
    trusting(&mut app, TrustLevel::Original);
    app.show_trusted();
    assert!(
        app.status.contains("O shows the original"),
        "{}",
        app.status
    );
    assert!(app.original.is_none());
    app.status.clear();
    app.show_trusted();
    assert!(app.status.is_empty(), "not again for the same message");
}

#[test]
fn an_untrusted_sender_shows_nothing_by_itself() {
    let mut app = reading("e1");
    let before = app.status.clone();
    app.show_trusted();
    assert_eq!(app.status, before);
    assert!(app.original.is_none());
}

#[test]
fn an_earlier_messages_trusted_original_closes_but_one_asked_for_stays() {
    let mut app = reading("e2");
    app.original = Some(view_for("e1", Origin::Trusted, OriginalPlace::Inline));
    app.show_trusted();
    assert!(app.original.is_none(), "shown by itself for e1");

    let mut app = reading("e2");
    app.original = Some(view_for("e1", Origin::Asked, OriginalPlace::Inline));
    app.show_trusted();
    assert!(app.original.is_some(), "O's stays");
}

#[test]
fn a_trust_change_closes_what_was_shown_by_itself() {
    let mut app = reading("e1");
    trusting(&mut app, TrustLevel::OriginalAndRemote);
    app.original = Some(view_for("e1", Origin::Trusted, OriginalPlace::Inline));
    app.open_trust_panel();
    // OriginalAndRemote steps to ask each time.
    assert_eq!(app.step_selected(), Some(("bob@example.com".into(), None)));
    assert!(app.original.is_some(), "not before the list closes");
    app.apply_trust_panel();
    assert!(app.original.is_none(), "remote content no longer allowed");

    let mut app = reading("e1");
    app.original = Some(view_for("e1", Origin::Asked, OriginalPlace::Inline));
    app.open_trust_panel();
    app.step_selected();
    app.apply_trust_panel();
    assert!(app.original.is_some(), "one asked for isn't the trust's");
}
