//! What the status says about a window's remote content (#255): it must say
//! what's enforced, whenever `L` was pressed.

use super::*;

/// An original being loaded, for `email_id`, nothing reading its commands
/// (a send to a closed channel is ignored).
pub(crate) fn view_for(email_id: &str, origin: Origin, place: OriginalPlace) -> OriginalView {
    let (commands, _) = mpsc::unbounded_channel();
    OriginalView {
        session: 1,
        email_id: email_id.into(),
        origin,
        place,
        subject: "s".into(),
        remote: RemoteContent::Blocked,
        showing: Showing::Loading,
        links: Vec::new(),
        typed: String::new(),
        scroll: 0,
        view_lines: 0,
        snap: Snap::for_pane(800),
        asked_px: 800,
        commands,
    }
}

/// The original in its window, still loading, remote content blocked.
fn loading_in_window() -> App {
    let mut app = crate::app::test_support::app(vec![("a", Vec::new())]);
    app.original = Some(view_for("e", Origin::Asked, OriginalPlace::Window));
    app
}

fn shown(app: &mut App) {
    app.apply_original(OriginalUpdate {
        session: 1,
        update: Update::Shown {
            links: Vec::new(),
            remote: RemoteContent::Blocked,
        },
    });
}

#[test]
fn a_window_shown_blocked_says_l_loads_remote_content() {
    let mut app = loading_in_window();
    shown(&mut app);
    assert_eq!(
        app.status,
        "The original is in its window: L loads remote content"
    );
}

#[test]
fn l_pressed_while_loading_is_what_the_shown_window_says() {
    let mut app = loading_in_window();
    app.load_original_remote();
    shown(&mut app);
    assert!(
        !app.status.contains("L loads"),
        "remote content is allowed, yet: {}",
        app.status
    );
    assert!(
        app.status.contains("remote content loaded"),
        "{}",
        app.status
    );
}

#[test]
fn a_trusted_level_allows_remote_content_but_never_undoes_l() {
    let mut app = loading_in_window();
    app.apply_original(OriginalUpdate {
        session: 1,
        update: Update::Shown {
            links: Vec::new(),
            remote: RemoteContent::Allowed,
        },
    });
    assert_eq!(
        app.original.as_ref().map(|v| v.remote),
        Some(RemoteContent::Allowed)
    );
    let mut app = loading_in_window();
    app.load_original_remote();
    shown(&mut app);
    assert_eq!(
        app.original.as_ref().map(|v| v.remote),
        Some(RemoteContent::Allowed),
        "L while it loaded stays"
    );
}

#[test]
fn a_trusted_sender_not_shown_closes_and_says_why() {
    let mut app = loading_in_window();
    app.apply_original(OriginalUpdate {
        session: 1,
        update: Update::NotTrusted(Some("why".into())),
    });
    assert!(app.original.is_none());
    assert_eq!(app.status, "why");
}
