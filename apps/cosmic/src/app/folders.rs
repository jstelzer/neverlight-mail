//! Creating, renaming and deleting folders (#331, core `folders`): one
//! dialog, opened from a folder's right-click menu or the account header's
//! button. It stays open until the server answers, and shows why not.
//!
//! A delete waits for the account's move under way, and moves wait for it:
//! it reads where each email is before moving it to Trash, so a move in
//! between would leave the email in both.

use cosmic::app::Task;
use cosmic::widget;
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::folders;
use neverlight_mail_core::models::Folder;
use neverlight_mail_core::policy::{Doing, Urgency};

use super::{AppModel, Message};

/// The folder a change is about, as it was when asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderRef {
    pub mailbox_id: String,
    pub name: String,
}

impl From<&Folder> for FolderRef {
    fn from(folder: &Folder) -> Self {
        FolderRef {
            mailbox_id: folder.mailbox_id.clone(),
            name: folder.name.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderChange {
    /// In `parent`, or at the top level.
    Create {
        parent: Option<FolderRef>,
    },
    Rename(FolderRef),
    /// Its mail goes to Trash first.
    Delete(FolderRef),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderPhase {
    /// The name is typed, or the delete confirmed.
    Asking,
    /// A delete waits for the account's move under way.
    Waiting,
    Sending,
}

#[derive(Debug)]
pub struct FolderDialog {
    pub account_id: String,
    pub change: FolderChange,
    /// The name as typed; unused by a delete.
    pub name: String,
    pub phase: FolderPhase,
    /// Why the last try didn't work.
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum FolderMsg {
    Open(String, FolderChange),
    NameChanged(String),
    Submit,
    Close,
    Done(Result<(), Failure>),
}

/// The dialog's name field, focused on opening.
pub fn name_id() -> widget::Id {
    widget::Id::new("folder-name")
}

impl AppModel {
    pub(super) fn handle_folder(&mut self, message: FolderMsg) -> Task<Message> {
        match message {
            FolderMsg::Open(account_id, change) => {
                return self.open_folder_dialog(account_id, change);
            }
            FolderMsg::NameChanged(name) => {
                if let Some(dialog) = self.asking_folder() {
                    dialog.name = name;
                }
            }
            FolderMsg::Submit => return self.submit_folder(),
            FolderMsg::Close => self.close_folder_dialog(),
            FolderMsg::Done(result) => return self.folder_done(result),
        }
        Task::none()
    }

    fn open_folder_dialog(&mut self, account_id: String, change: FolderChange) -> Task<Message> {
        // A menu is out of reach under the dialog; one under way stays.
        if self.folder_dialog.is_some() {
            return Task::none();
        }
        let (name, focus) = match &change {
            FolderChange::Create { .. } => (String::new(), true),
            FolderChange::Rename(folder) => (folder.name.clone(), true),
            FolderChange::Delete(_) => (String::new(), false),
        };
        self.folder_dialog = Some(FolderDialog {
            account_id,
            change,
            name,
            phase: FolderPhase::Asking,
            error: None,
        });
        match focus {
            true => widget::text_input::focus(name_id()),
            false => Task::none(),
        }
    }

    /// Cancel, or Esc. A change already sent can't be taken back, so its
    /// dialog stays for the answer.
    pub(super) fn close_folder_dialog(&mut self) {
        if self
            .folder_dialog
            .as_ref()
            .is_some_and(|d| d.phase != FolderPhase::Sending)
        {
            self.folder_dialog = None;
        }
    }

    /// The dialog, if it's waiting for the user.
    fn asking_folder(&mut self) -> Option<&mut FolderDialog> {
        self.folder_dialog
            .as_mut()
            .filter(|d| d.phase == FolderPhase::Asking)
    }

    fn submit_folder(&mut self) -> Task<Message> {
        let Some(dialog) = self.asking_folder() else {
            return Task::none();
        };
        dialog.error = None;
        let moving = matches!(dialog.change, FolderChange::Delete(_));
        let account_id = dialog.account_id.clone();
        if moving && self.mutation_in_flight_accounts.contains(&account_id) {
            if let Some(dialog) = self.folder_dialog.as_mut() {
                dialog.phase = FolderPhase::Waiting;
            }
            return Task::none();
        }
        self.send_folder_change()
    }

    /// The account's moves are done: run the delete waiting for them.
    pub(super) fn run_waiting_folder_delete(&mut self, account_id: &str) -> Task<Message> {
        let waiting = self
            .folder_dialog
            .as_ref()
            .is_some_and(|d| d.phase == FolderPhase::Waiting && d.account_id == account_id);
        if !waiting || self.mutation_in_flight_accounts.contains(account_id) {
            return Task::none();
        }
        self.send_folder_change()
    }

    fn send_folder_change(&mut self) -> Task<Message> {
        let Some(dialog) = self.folder_dialog.as_mut() else {
            return Task::none();
        };
        let account_id = dialog.account_id.clone();
        let change = dialog.change.clone();
        let name = dialog.name.clone();
        let client = self
            .accounts
            .iter()
            .find(|a| a.config.id == account_id)
            .and_then(|a| a.client.clone());
        let Some(client) = client else {
            dialog.phase = FolderPhase::Asking;
            dialog.error = Some("The account isn't connected".into());
            return Task::none();
        };
        dialog.phase = FolderPhase::Sending;
        let mut tasks = Vec::new();
        if let FolderChange::Delete(folder) = &change {
            self.mutation_in_flight_accounts.insert(account_id.clone());
            tasks.push(self.leave_folder(&account_id, &folder.mailbox_id));
        }
        tasks.push(cosmic::task::future(async move {
            let result = run(&client, &change, &name).await;
            Message::Folder(FolderMsg::Done(result))
        }));
        Task::batch(tasks)
    }

    /// Select the Inbox if the folder about to go is selected: a refresh
    /// that finds the selected folder gone reports it.
    fn leave_folder(&mut self, account_id: &str, mailbox_id: &str) -> Task<Message> {
        let selected = self.active_account_id() == account_id
            && self.selected_mailbox().as_deref() == Some(mailbox_id);
        match self.account_index(account_id) {
            Some(idx) if selected => self.select_default_folder_for_account(idx),
            _ => Task::none(),
        }
    }

    fn folder_done(&mut self, result: Result<(), Failure>) -> Task<Message> {
        let Some(mut dialog) = self.folder_dialog.take() else {
            return Task::none();
        };
        let account_id = dialog.account_id.clone();
        let deleting = matches!(dialog.change, FolderChange::Delete(_));
        let mut tasks = Vec::new();
        match result {
            Ok(()) => {
                self.status_message = match &dialog.change {
                    FolderChange::Create { .. } => format!("Created {}", dialog.name.trim()),
                    FolderChange::Rename(folder) => {
                        format!("Renamed {} to {}", folder.name, dialog.name.trim())
                    }
                    FolderChange::Delete(folder) => format!("Deleted {}", folder.name),
                };
                tasks.push(self.dispatch(Message::Refresh(Urgency::Forced)));
            }
            Err(e) => {
                log::error!("Changing a folder failed: {e}");
                dialog.phase = FolderPhase::Asking;
                dialog.error = Some(e.to_string());
                self.folder_dialog = Some(dialog);
                if let Some(idx) = self.account_index(&account_id) {
                    tasks.push(self.handle_failure(idx, &e, Doing::Action));
                }
                // Some of its mail may have moved to Trash already.
                if deleting {
                    tasks.push(self.dispatch(Message::Refresh(Urgency::Forced)));
                }
            }
        }
        if deleting {
            self.mutation_in_flight_accounts.remove(&account_id);
            tasks.push(self.try_run_next_move_intent_for(&account_id));
        }
        Task::batch(tasks)
    }

    /// The dialog over the main view, while open.
    pub(super) fn folder_dialog_view(&self) -> Option<cosmic::Element<'_, Message>> {
        let dialog = self.folder_dialog.as_ref()?;
        Some(crate::ui::folders::dialog(
            dialog,
            self.folders_of(&dialog.account_id),
        ))
    }
}

async fn run(client: &JmapClient, change: &FolderChange, name: &str) -> Result<(), Failure> {
    match change {
        FolderChange::Create { parent } => {
            let parent = parent.as_ref().map(|p| p.mailbox_id.as_str());
            folders::create(client, name, parent).await.map(drop)
        }
        FolderChange::Rename(folder) => folders::rename(client, &folder.mailbox_id, name).await,
        FolderChange::Delete(folder) => folders::delete(client, &folder.mailbox_id).await,
    }
    .map_err(Failure::from)
}

#[cfg(test)]
#[path = "folders_tests.rs"]
mod tests;
