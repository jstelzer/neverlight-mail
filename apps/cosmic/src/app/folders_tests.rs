use cosmic::app::Core;
use neverlight_mail_core::config::{
    AccountCapabilities, AccountConfig, AuthMethod, HistorySync, LayoutConfig,
};
use neverlight_mail_core::error::Recovery;

use super::*;
use crate::app::AccountState;
use crate::ui::folders::entries;

fn folder(mailbox_id: &str, name: &str, role: Option<&str>, parent: Option<&str>) -> Folder {
    Folder {
        name: name.into(),
        path: name.into(),
        unread_count: 0,
        total_count: 2,
        mailbox_id: mailbox_id.into(),
        role: role.map(str::to_string),
        sort_order: 0,
        parent_id: parent.map(str::to_string),
        rights: Default::default(),
    }
}

/// Account "a", not connected: Inbox, Receipts (selected) and 2026 in it.
fn model() -> AppModel {
    let mut app = AppModel::build(Core::default(), None, &LayoutConfig::default());
    let mut account = AccountState::new(AccountConfig {
        id: "a".into(),
        label: "a".into(),
        jmap_url: String::new(),
        username: "a".into(),
        auth: AuthMethod::AppPassword {
            token: String::new(),
        },
        email_addresses: Vec::new(),
        capabilities: AccountCapabilities::default(),
        history_sync: HistorySync::Off,
    });
    account.folders = vec![
        folder("mb-1", "INBOX", Some("inbox"), None),
        folder("mb-2", "Receipts", None, None),
        folder("mb-3", "2026", None, Some("mb-2")),
    ];
    app.accounts.push(account);
    app.active_account = Some(0);
    app.selected_folder = Some(1);
    app.selected_mailbox_id = Some("mb-2".into());
    app
}

fn delete(app: &AppModel, at: usize) -> FolderChange {
    FolderChange::Delete(FolderRef::from(&app.accounts[0].folders[at]))
}

fn open(app: &mut AppModel, change: FolderChange) {
    let _ = app.handle_folder(FolderMsg::Open("a".into(), change));
}

fn dialog(app: &AppModel) -> &FolderDialog {
    app.folder_dialog.as_ref().expect("dialog open")
}

#[test]
fn the_menu_offers_what_the_folder_allows() {
    let app = model();
    let all = &app.accounts[0].folders;
    let labels = |at: usize| -> Vec<_> {
        entries(all, &all[at])
            .into_iter()
            .map(|(label, change)| (label, change.is_some()))
            .collect()
    };
    assert_eq!(labels(0), [("New subfolder…", true)], "a system folder");
    assert_eq!(
        labels(1),
        [
            ("New subfolder…", true),
            ("Rename…", true),
            ("Delete (has subfolders)", false)
        ]
    );
    assert_eq!(labels(2)[2], ("Delete…", true));
}

#[test]
fn a_delete_waits_for_the_move_under_way() {
    let mut app = model();
    app.mutation_in_flight_accounts.insert("a".into());
    let change = delete(&app, 2);
    open(&mut app, change);
    let _ = app.handle_folder(FolderMsg::Submit);
    assert_eq!(dialog(&app).phase, FolderPhase::Waiting);

    // The move is done: the delete runs, and says it can't here.
    app.mutation_in_flight_accounts.remove("a");
    let _ = app.try_run_next_move_intent_for("a");
    assert_eq!(dialog(&app).phase, FolderPhase::Asking);
    assert_eq!(
        dialog(&app).error.as_deref(),
        Some("The account isn't connected")
    );
}

#[test]
fn deleting_the_selected_folder_goes_to_the_inbox_first() {
    let mut app = model();
    let _ = app.leave_folder("a", "mb-3");
    assert_eq!(app.selected_mailbox().as_deref(), Some("mb-2"), "another");
    let _ = app.leave_folder("a", "mb-2");
    assert_eq!(app.selected_mailbox().as_deref(), Some("mb-1"));
}

#[test]
fn a_failed_delete_keeps_the_dialog_and_lets_moves_run() {
    let mut app = model();
    let change = delete(&app, 2);
    open(&mut app, change);
    app.mutation_in_flight_accounts.insert("a".into());
    app.folder_dialog.as_mut().expect("open").phase = FolderPhase::Sending;
    // Sent: closing doesn't hide the answer.
    let _ = app.handle_folder(FolderMsg::Close);
    let _ = app.handle_folder(FolderMsg::Done(Err(Failure {
        recovery: Recovery::Permanent,
        message: "still has mail".into(),
    })));
    assert_eq!(dialog(&app).phase, FolderPhase::Asking);
    assert_eq!(dialog(&app).error.as_deref(), Some("still has mail"));
    assert!(app.mutation_in_flight_accounts.is_empty());
}

#[test]
fn a_created_folder_closes_the_dialog() {
    let mut app = model();
    open(&mut app, FolderChange::Create { parent: None });
    let _ = app.handle_folder(FolderMsg::NameChanged(" Trips ".into()));
    app.folder_dialog.as_mut().expect("open").phase = FolderPhase::Sending;
    let _ = app.handle_folder(FolderMsg::Done(Ok(())));
    assert!(app.folder_dialog.is_none());
}
