//! What the status says about a window's remote content (#255): it must say
//! what's enforced, whenever `L` was pressed.

use super::*;

/// The original in its window, still loading, remote content blocked.
fn loading_in_window() -> App {
    let mut app = crate::app::test_support::app(vec![("a", Vec::new())]);
    // Nothing reads the commands: a send to a closed channel is ignored.
    let (commands, _) = mpsc::unbounded_channel();
    app.original = Some(OriginalView {
        session: 1,
        place: OriginalPlace::Window,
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
    });
    app
}

fn shown(app: &mut App) {
    app.apply_original(OriginalUpdate {
        session: 1,
        update: Update::Shown { links: Vec::new() },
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
