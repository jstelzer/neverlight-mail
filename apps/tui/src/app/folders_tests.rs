use super::*;
use crate::app::test_support::{app, folder};
use neverlight_mail_core::error::Recovery;

fn folders() -> Vec<Folder> {
    let mut child = folder("mb-3", "2026", None);
    child.parent_id = Some("mb-2".into());
    vec![
        folder("mb-1", "Inbox", Some("inbox")),
        folder("mb-2", "Receipts", None),
        child,
    ]
}

/// The panel open on `selected`, with `keys` pressed.
fn pressed(selected: usize, keys: &[KeyCode]) -> App {
    let mut app = app(vec![("a", folders())]);
    app.selected_folder = selected;
    app.open_folder_panel();
    for key in keys {
        app.handle_folder_key(*key);
    }
    app
}

fn panel(app: &App) -> &FolderPanel {
    app.folder_panel.as_ref().expect("panel open")
}

fn error(app: &App) -> &str {
    panel(app).error.as_deref().expect("an error")
}

#[test]
fn a_rename_starts_at_the_name_and_types() {
    let app = pressed(
        1,
        &[KeyCode::Char('r'), KeyCode::Backspace, KeyCode::Char('y')],
    );
    let FolderStep::Asking { change, name } = &panel(&app).step else {
        panic!("not asking");
    };
    assert!(matches!(change, FolderChange::Rename(f) if f.mailbox_id == "mb-2"));
    assert_eq!(name, "Receipty");
}

#[test]
fn a_system_folder_and_one_with_subfolders_arent_deleted() {
    let app = pressed(0, &[KeyCode::Char('x')]);
    assert!(error(&app).contains("system folder"), "{}", error(&app));
    assert_eq!(panel(&app).step, FolderStep::Menu);

    let app = pressed(1, &[KeyCode::Char('x')]);
    assert!(error(&app).contains("folders in it"), "{}", error(&app));
    assert_eq!(panel(&app).step, FolderStep::Menu);
}

#[test]
fn only_y_confirms_a_delete_and_esc_goes_back() {
    let mut app = pressed(2, &[KeyCode::Char('x'), KeyCode::Enter]);
    assert!(matches!(panel(&app).step, FolderStep::Asking { .. }));
    assert_eq!(panel(&app).error, None, "Enter sent it");

    app.handle_folder_key(KeyCode::Char('y'));
    assert_eq!(error(&app), "a isn't connected");
    assert!(matches!(panel(&app).step, FolderStep::Asking { .. }));

    app.handle_folder_key(KeyCode::Esc);
    assert_eq!(panel(&app).step, FolderStep::Menu);
    app.handle_folder_key(KeyCode::Esc);
    assert!(app.folder_panel.is_none());
}

#[test]
fn a_failure_keeps_the_panel_and_what_was_typed() {
    let mut app = pressed(1, &[]);
    let change = FolderChange::Create { parent: None };
    app.folder_panel.as_mut().expect("open").step = FolderStep::Working {
        change: change.clone(),
        name: "Trips".into(),
    };
    // Sent: Esc doesn't hide the answer.
    app.handle_folder_key(KeyCode::Esc);
    app.apply_folder(FolderResult {
        result: Err(Failure {
            recovery: Recovery::Permanent,
            message: "taken".into(),
        }),
    });
    assert_eq!(error(&app), "taken");
    let name = "Trips".to_string();
    assert_eq!(panel(&app).step, FolderStep::Asking { change, name });
}

#[test]
fn the_selection_follows_its_folder_when_the_list_changes() {
    let mut app = app(vec![("a", folders())]);
    app.selected_folder = 1;
    let mut more = folders();
    more.insert(1, folder("mb-9", "Archive", None));
    app.set_folders(0, more);
    assert_eq!(app.selected_mailbox_id().as_deref(), Some("mb-2"));

    app.set_folders(
        0,
        vec![folder("mb-9", "Archive", None), folders().remove(0)],
    );
    assert_eq!(
        app.selected_mailbox_id().as_deref(),
        Some("mb-1"),
        "a deleted folder's selection goes to the Inbox"
    );
}
