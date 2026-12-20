//! Folders (#331): the account header's New folder button, a folder's
//! right-click menu, and the dialog that names or deletes one.

use cosmic::Element;
use cosmic::widget;
use cosmic::widget::menu;
use neverlight_mail_core::folders::{self, delete_warning};
use neverlight_mail_core::models::Folder;
use neverlight_mail_core::rights::Right;

use crate::app::folders::{FolderChange, FolderDialog, FolderMsg, FolderPhase, FolderRef, name_id};
use crate::app::{AccountState, Message};

/// The button, where the account is connected and may have new top-level
/// folders.
pub fn new_button(acct: &AccountState) -> Option<Element<'static, Message>> {
    let client = acct.client.as_ref()?;
    folders::check_top_level(client).ok()?;
    let create = FolderChange::Create { parent: None };
    Some(
        widget::button::icon(widget::icon::from_name("folder-new-symbolic"))
            .on_press(open(acct, create))
            .padding(4)
            .class(cosmic::theme::Button::Text)
            .tooltip("New folder")
            .into(),
    )
}

fn open(acct: &AccountState, change: FolderChange) -> Message {
    Message::Folder(FolderMsg::Open(acct.config.id.clone(), change))
}

/// `row` with the folder's right-click menu: what its rights and role allow.
pub fn with_menu<'a>(
    row: impl Into<Element<'a, Message>>,
    acct: &AccountState,
    folder: &Folder,
) -> Element<'a, Message> {
    let items: Vec<menu::Tree<Message>> = entries(&acct.folders, folder)
        .into_iter()
        .map(|(label, change)| {
            let button = menu::menu_button(vec![widget::text::body(label).into()])
                .on_press_maybe(change.map(|c| open(acct, c)));
            menu::Tree::from(Element::from(button))
        })
        .collect();
    let items = (!items.is_empty()).then_some(items);
    widget::context_menu(row, items).into()
}

/// The menu's entries; one with no change is shown but can't be chosen.
pub(crate) fn entries(
    all: &[Folder],
    folder: &Folder,
) -> Vec<(&'static str, Option<FolderChange>)> {
    let this = FolderRef::from(folder);
    let role = folder.role.as_deref();
    let mut entries = Vec::new();
    if folder.rights.may(Right::CreateChild) {
        let parent = Some(this.clone());
        entries.push(("New subfolder…", Some(FolderChange::Create { parent })));
    }
    if folders::check_rename(folder.rights, &folder.name, role).is_ok() {
        entries.push(("Rename…", Some(FolderChange::Rename(this.clone()))));
    }
    if folders::check_delete(folder.rights, &folder.name, role).is_ok() {
        let has_subfolders = all
            .iter()
            .any(|f| f.parent_id.as_deref() == Some(folder.mailbox_id.as_str()));
        entries.push(match has_subfolders {
            true => ("Delete (has subfolders)", None),
            false => ("Delete…", Some(FolderChange::Delete(this))),
        });
    }
    entries
}

pub fn dialog<'a>(dialog: &'a FolderDialog, all: &[Folder]) -> Element<'a, Message> {
    let asking = dialog.phase == FolderPhase::Asking;
    let (title, button) = match (&dialog.change, dialog.phase) {
        (FolderChange::Create { parent: None }, _) => ("New folder".to_string(), "Create"),
        (FolderChange::Create { parent: Some(p) }, _) => {
            (format!("New folder in {}", p.name), "Create")
        }
        (FolderChange::Rename(f), _) => (format!("Rename {}", f.name), "Rename"),
        (FolderChange::Delete(f), FolderPhase::Asking) => (format!("Delete {}?", f.name), "Delete"),
        (FolderChange::Delete(f), FolderPhase::Waiting) => {
            (format!("Deleting {} after the move…", f.name), "Delete")
        }
        (FolderChange::Delete(f), FolderPhase::Sending) => {
            (format!("Deleting {}…", f.name), "Delete")
        }
    };
    let submit = asking.then_some(Message::Folder(FolderMsg::Submit));
    let cancel =
        (dialog.phase != FolderPhase::Sending).then_some(Message::Folder(FolderMsg::Close));
    let mut view = widget::dialog().title(title);
    view = match &dialog.change {
        FolderChange::Delete(folder) => {
            let emails = all
                .iter()
                .find(|f| f.mailbox_id == folder.mailbox_id)
                .map_or(0, |f| f.total_count);
            view.body(delete_warning(emails))
                .primary_action(widget::button::destructive(button).on_press_maybe(submit))
        }
        FolderChange::Create { .. } | FolderChange::Rename(_) => {
            let field = widget::text_input("Name", &dialog.name)
                .id(name_id())
                .on_input(|v| Message::Folder(FolderMsg::NameChanged(v)))
                .on_submit(|_| Message::Folder(FolderMsg::Submit));
            view.control(field)
                .primary_action(widget::button::suggested(button).on_press_maybe(submit))
        }
    };
    if let Some(error) = &dialog.error {
        view = view.control(widget::text::body(error.as_str()));
    }
    view.secondary_action(widget::button::standard("Cancel").on_press_maybe(cancel))
        .into()
}
