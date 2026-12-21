//! Creating, renaming and deleting folders (#331, core `folders`): `F`
//! opens a panel on the selected folder. It stays open until the server
//! answers, and shows why not.
//!
//! One key and a panel, not keys on the folder pane: loading a list moves
//! the focus, so a `d` meant for a folder could trash a message.

use crossterm::event::KeyCode;
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::folders;
use neverlight_mail_core::models::Folder;
use neverlight_mail_core::policy::{Doing, Urgency};
use neverlight_mail_core::rights::Right;

use super::{AccountLane, App, AppEvent, BgResult};

/// The folder a change is about, as it was when the panel opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderRef {
    pub mailbox_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderChange {
    /// In `parent`, or at the top level.
    Create {
        parent: Option<FolderRef>,
    },
    Rename(FolderRef),
    /// Its mail goes to Trash first.
    Delete {
        folder: FolderRef,
        emails: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderStep {
    /// Which change: `n`, `s`, `r` or `x`.
    Menu,
    /// Typing the name; a delete has none and waits for `y`.
    Asking {
        change: FolderChange,
        name: String,
    },
    Working {
        change: FolderChange,
        name: String,
    },
}

#[derive(Debug)]
pub struct FolderPanel {
    pub account_idx: usize,
    /// The folder selected when it opened; none on the Outbox row.
    pub folder: Option<Folder>,
    pub step: FolderStep,
    /// Why the last try, or a choice from the menu, didn't work.
    pub error: Option<String>,
}

/// A change the server answered.
pub struct FolderResult {
    pub result: Result<(), Failure>,
}

/// What `code` in the menu asks for, about `folder` among `all`: a change
/// to ask for, or why it can't be.
fn choose(
    code: KeyCode,
    folder: Option<&Folder>,
    all: &[Folder],
) -> Option<Result<FolderStep, String>> {
    let asking = |change, name: &str| {
        let name = name.to_string();
        Some(Ok(FolderStep::Asking { change, name }))
    };
    if code == KeyCode::Char('n') {
        return asking(FolderChange::Create { parent: None }, "");
    }
    if !matches!(code, KeyCode::Char('s' | 'r' | 'x')) {
        return None;
    }
    let Some(folder) = folder else {
        return Some(Err("No folder is selected".into()));
    };
    let this = FolderRef {
        mailbox_id: folder.mailbox_id.clone(),
        name: folder.name.clone(),
    };
    let role = folder.role.as_deref();
    let refused = match code {
        KeyCode::Char('s') => folder
            .rights
            .require(Right::CreateChild, &folder.name)
            .map_err(|e| e.to_string()),
        KeyCode::Char('r') => {
            folders::check_rename(folder.rights, &folder.name, role).map_err(|e| e.to_string())
        }
        _ => folders::check_delete(folder.rights, &folder.name, role).map_err(|e| e.to_string()),
    };
    if let Err(why) = refused {
        return Some(Err(why));
    }
    match code {
        KeyCode::Char('s') => asking(FolderChange::Create { parent: Some(this) }, ""),
        KeyCode::Char('r') => asking(FolderChange::Rename(this), &folder.name),
        _ if all
            .iter()
            .any(|f| f.parent_id.as_deref() == Some(folder.mailbox_id.as_str())) =>
        {
            Some(Err(
                folders::FolderRefusal::HasSubfolders(this.name).to_string()
            ))
        }
        _ => {
            let emails = folder.total_count;
            asking(
                FolderChange::Delete {
                    folder: this,
                    emails,
                },
                "",
            )
        }
    }
}

impl App {
    /// `F`: the panel, on the selected folder.
    pub(super) fn open_folder_panel(&mut self) {
        let folder = self.active().folders.get(self.selected_folder).cloned();
        self.folder_panel = Some(FolderPanel {
            account_idx: self.active_account,
            folder,
            step: FolderStep::Menu,
            error: None,
        });
    }

    pub(super) fn handle_folder_key(&mut self, code: KeyCode) -> AppEvent {
        let Some(panel) = self.folder_panel.as_mut() else {
            return AppEvent::Continue;
        };
        match &mut panel.step {
            // Already sent: it can't be taken back, so wait for the answer.
            FolderStep::Working { .. } => {}
            FolderStep::Menu => {
                if matches!(code, KeyCode::Esc | KeyCode::Char('q')) {
                    self.folder_panel = None;
                    return AppEvent::Continue;
                }
                let all = &self.accounts[panel.account_idx].folders;
                match choose(code, panel.folder.as_ref(), all) {
                    Some(Ok(step)) => {
                        panel.step = step;
                        panel.error = None;
                    }
                    Some(Err(why)) => panel.error = Some(why),
                    None => {}
                }
            }
            FolderStep::Asking { change, name } => {
                let deleting = matches!(change, FolderChange::Delete { .. });
                match code {
                    KeyCode::Esc => {
                        panel.step = FolderStep::Menu;
                        panel.error = None;
                    }
                    KeyCode::Char('y') if deleting => self.send_folder_change(),
                    KeyCode::Enter if !deleting => self.send_folder_change(),
                    KeyCode::Backspace if !deleting => {
                        name.pop();
                    }
                    KeyCode::Char(c) if !deleting => name.push(c),
                    _ => {}
                }
            }
        }
        AppEvent::Continue
    }

    /// Send the change asked for, after the account's moves: a delete reads
    /// where each email is before moving it to Trash, so a move in between
    /// would leave the email in both.
    fn send_folder_change(&mut self) {
        let Some(panel) = self.folder_panel.as_mut() else {
            return;
        };
        let FolderStep::Asking { change, name } = panel.step.clone() else {
            return;
        };
        let acct = &self.accounts[panel.account_idx];
        let Some(client) = acct.client.clone() else {
            panel.error = Some(format!("{} isn't connected", acct.config.label));
            return;
        };
        let account_id = acct.config.id.clone();
        panel.error = None;
        panel.step = FolderStep::Working {
            change: change.clone(),
            name: name.clone(),
        };
        let tx = self.bg_tx.clone();
        self.queue_account_lane(&account_id, AccountLane::Mutation, async move {
            let result = run(&client, &change, &name).await;
            let _ = tx.send(BgResult::Folder(FolderResult { result }));
        });
    }

    pub(super) fn apply_folder(&mut self, answer: FolderResult) {
        let Some(panel) = self.folder_panel.as_mut() else {
            return;
        };
        let FolderStep::Working { change, name } = panel.step.clone() else {
            return;
        };
        let deleting = matches!(change, FolderChange::Delete { .. });
        // The panel keeps the keys until now, so this is the active account.
        let account_idx = panel.account_idx;
        match answer.result {
            Ok(()) => {
                self.folder_panel = None;
                self.status = match &change {
                    FolderChange::Create { .. } => format!("Created {}", name.trim()),
                    FolderChange::Rename(folder) => {
                        format!("Renamed {} to {}", folder.name, name.trim())
                    }
                    FolderChange::Delete { folder, .. } => format!("Deleted {}", folder.name),
                };
                self.request_refresh(Urgency::Forced);
            }
            Err(e) => {
                log::error!("Changing a folder failed: {e}");
                panel.step = FolderStep::Asking { change, name };
                panel.error = Some(e.to_string());
                self.handle_failure(account_idx, &e, Doing::Action);
                // Some of its mail may have moved to Trash already.
                if deleting {
                    self.request_refresh(Urgency::Forced);
                }
            }
        }
    }

    /// `account_idx`'s folders as the server has them now. The selection
    /// stays on its folder wherever that moved to, or goes to the Inbox if
    /// it's gone; the Outbox row stays the Outbox row.
    pub(super) fn set_folders(&mut self, account_idx: usize, folders: Vec<Folder>) {
        let folders = super::rules::without_rules_folder(folders);
        self.announce_new_mail(account_idx, &folders);
        if account_idx != self.active_account {
            self.accounts[account_idx].folders = folders;
            return;
        }
        let in_outbox = self.in_outbox();
        let selected = self.selected_mailbox_id();
        self.accounts[account_idx].folders = folders;
        let folders = &self.accounts[account_idx].folders;
        if in_outbox {
            self.selected_folder = folders.len();
        } else if let Some(id) = selected {
            self.selected_folder = folders
                .iter()
                .position(|f| f.mailbox_id == id)
                .or_else(|| {
                    folders
                        .iter()
                        .position(|f| f.role.as_deref() == Some("inbox"))
                })
                .unwrap_or(0);
        }
    }
}

async fn run(client: &JmapClient, change: &FolderChange, name: &str) -> Result<(), Failure> {
    match change {
        FolderChange::Create { parent } => {
            let parent = parent.as_ref().map(|p| p.mailbox_id.as_str());
            folders::create(client, name, parent).await.map(drop)
        }
        FolderChange::Rename(folder) => folders::rename(client, &folder.mailbox_id, name).await,
        FolderChange::Delete { folder, .. } => folders::delete(client, &folder.mailbox_id).await,
    }
    .map_err(Failure::from)
}

#[cfg(test)]
#[path = "folders_tests.rs"]
mod tests;
