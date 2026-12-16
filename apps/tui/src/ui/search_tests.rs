use neverlight_mail_core::policy::Response;

use super::*;

#[test]
fn before_the_server_the_hint_says_what_the_device_covers() {
    let hint = coverage(&ServerStatus::NotAsked, 3).expect("a hint");
    assert!(hint.contains("this device"), "{hint}");
    assert!(hint.contains("opened"), "{hint}");
    assert!(hint.contains("Enter searches the server"), "{hint}");
}

#[test]
fn no_local_matches_still_points_at_the_server() {
    let hint = coverage(&ServerStatus::NotAsked, 0).expect("a hint");
    assert!(hint.contains("No matches on this device"), "{hint}");
    assert!(hint.contains("Enter searches the server"), "{hint}");
}

#[test]
fn asking_says_so_and_an_answer_needs_no_hint() {
    assert_eq!(
        coverage(&ServerStatus::Asking, 2),
        Some(" Searching the server… ")
    );
    let answered = ServerStatus::Answered {
        more: false,
        failed: vec![("a".into(), Response::Reconnect)],
    };
    assert_eq!(coverage(&answered, 0), None);
}

#[test]
fn after_a_move_each_row_shows_its_own_snippet() {
    // #236: the snippet goes with its thread, not with its place.
    use crate::app::test_support::{app, email, folder, move_selected_away, show_server_hits};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::widgets::List;

    let mut app = app(vec![("a", vec![folder("mb-1", "Inbox", Some("inbox"))])]);
    show_server_hits(
        &mut app,
        "a",
        vec![
            email("a", "e3", "t3", "mb-1", 300),
            email("a", "e2", "t2", "mb-1", 200),
            email("a", "e1", "t1", "mb-1", 100),
        ],
    );
    move_selected_away(&mut app);
    let search = app.search.as_ref().expect("a search");
    let mut terminal = Terminal::new(TestBackend::new(60, 3)).expect("terminal");
    terminal
        .draw(|frame| frame.render_widget(List::new(items(&app, search)), frame.area()))
        .expect("draw");
    let buffer = terminal.backend().buffer();
    let line = |y: u16| -> String {
        (0..buffer.area.width)
            .map(|x| buffer[(x, y)].symbol().to_string())
            .collect()
    };
    assert!(line(0).contains("— e2"), "{}", line(0));
    assert!(line(1).contains("— e1"), "{}", line(1));
}
