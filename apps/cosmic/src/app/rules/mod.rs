//! Sorting rules (#339, core `rules`): one set for every app and account,
//! kept in a message in whichever account holds it.
//!
//! Each account is looked at (`load`) after each folder sync, so another
//! app's save is picked up; core `settle`s the home from what each holds.
//! Every email sync sorts what it found created (core `sort_new`): the
//! selected folder's (`sync_threads_task`) and, while there are rules, one
//! for each other account (`sort_new_mail`). Syncs wait until every account
//! that's connecting has been looked at once, so mail that came while the
//! app was closed is sorted too. Settings → Sorting rules edits them
//! (`editor.rs`).

pub mod editor;

use cosmic::app::Task;
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::config::AccountId;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::models::Folder;
use neverlight_mail_core::rules::{self, Found, Looks, RuleSet, SETTLE_WAIT, Settled, Version};

pub use editor::{Edit, RulesDialog};

use super::{AppModel, ConnectionState, Message};

/// The rules across the accounts (core `Looks`, by account id) and the
/// editor.
#[derive(Default)]
pub struct SortingRules {
    pub(in crate::app) looks: Looks<AccountId>,
    /// The editor, while open.
    pub(in crate::app) dialog: Option<RulesDialog>,
}

impl SortingRules {
    pub fn settled(&self) -> Settled<AccountId> {
        self.looks.settled()
    }

    pub fn failures(&self) -> impl Iterator<Item = (&AccountId, &String)> {
        self.looks.failures()
    }
}

/// `folders` less the rules' own (core `is_rules_folder`): it isn't mail to
/// show.
pub(in crate::app) fn without_rules_folder(mut folders: Vec<Folder>) -> Vec<Folder> {
    folders.retain(|f| !rules::is_rules_folder(&f.name, f.parent_id.as_deref(), f.role.as_deref()));
    folders
}

#[derive(Debug, Clone)]
pub enum RulesMsg {
    /// What an account holds (core `load`).
    Looked {
        account_id: AccountId,
        result: Result<Found, Failure>,
    },
    /// What sorting another account's new mail couldn't do.
    Sorted {
        account_id: AccountId,
        result: Result<Vec<String>, Failure>,
    },
    Open,
    Close,
    Edit(Edit),
    Save,
    Saved {
        account_id: AccountId,
        set: RuleSet,
        result: Result<Version, String>,
    },
}

impl AppModel {
    pub(in crate::app) fn handle_rules(&mut self, message: RulesMsg) -> Task<Message> {
        match message {
            // A removed account's late answer is dropped: it must not hold
            // rules again.
            RulesMsg::Looked { account_id, .. } | RulesMsg::Saved { account_id, .. }
                if self.account_index(&account_id).is_none() =>
            {
                log::info!("Sorting rules: dropped an answer for removed account {account_id}");
                Task::none()
            }
            RulesMsg::Looked { account_id, result } => {
                if let Err(e) = &result {
                    log::warn!("Looking for sorting rules failed: {e}");
                }
                self.rules
                    .looks
                    .take(account_id, result.map_err(|e| e.message));
                self.settle_rules();
                self.rules_found_again();
                Task::none()
            }
            RulesMsg::Sorted { account_id, result } => {
                let lines = match result {
                    Ok(lines) => lines,
                    Err(e) => vec![format!("Sorting new mail failed: {e}")],
                };
                self.report_sorting(&account_id, lines);
                Task::none()
            }
            RulesMsg::Open => self.open_rules(),
            RulesMsg::Close => {
                self.rules.dialog = None;
                Task::none()
            }
            RulesMsg::Edit(edit) => {
                self.edit_rules(edit);
                Task::none()
            }
            RulesMsg::Save => self.save_rules(),
            RulesMsg::Saved {
                account_id,
                set,
                result,
            } => self.rules_saved(account_id, set, result),
        }
    }

    /// Publish the rules once no account that's connecting waits for its
    /// first look.
    pub(in crate::app) fn settle_rules(&self) {
        let waiting = self.accounts.iter().any(|a| {
            !self.rules.looks.looked_at(&a.config.id)
                && matches!(
                    a.conn_state,
                    ConnectionState::Connecting
                        | ConnectionState::Syncing
                        | ConnectionState::Connected
                )
        });
        if !waiting {
            self.rules.looks.publish();
        }
    }

    /// Look at what `account_id` holds.
    pub(in crate::app) fn look_for_rules(&self, account_id: &str) -> Task<Message> {
        let Some(client) = self.account_client(account_id) else {
            return Task::none();
        };
        let account_id = account_id.to_owned();
        cosmic::task::future(async move {
            let result = rules::load(&client).await.map_err(Failure::from);
            Message::Rules(RulesMsg::Looked { account_id, result })
        })
    }

    /// While there are rules, sync `account_id`'s mail to sort what's new,
    /// unless the selected folder's sync does (`sync_threads_task`).
    pub(in crate::app) fn sort_new_mail(&self, account_id: &str) -> Task<Message> {
        let Some(idx) = self.account_index(account_id) else {
            return Task::none();
        };
        if self.active_account == Some(idx) && self.selected_folder.is_some() {
            return Task::none();
        }
        let (Some(client), Some(cache)) = (self.account_client(account_id), self.cache.clone())
        else {
            return Task::none();
        };
        let watcher = self.rules.looks.watcher();
        let account_id = account_id.to_owned();
        cosmic::task::future(async move {
            if watcher.clone().rules(SETTLE_WAIT).await.runs().is_none() {
                return Message::Noop;
            }
            let result =
                match neverlight_mail_core::sync::sync_email_changes(&client, &cache, &account_id)
                    .await
                {
                    Ok(changes) => {
                        Ok(
                            rules::sort_created(&client, &cache, &account_id, &changes, watcher)
                                .await,
                        )
                    }
                    Err(e) => Err(Failure::from(e)),
                };
            Message::Rules(RulesMsg::Sorted { account_id, result })
        })
    }

    /// Show what sorting couldn't do.
    pub(in crate::app) fn report_sorting(&mut self, account_id: &str, lines: Vec<String>) {
        let Some(last) = lines.last() else {
            return;
        };
        for line in &lines {
            log::warn!("{account_id}: {line}");
        }
        let label = self
            .account_index(account_id)
            .map(|i| self.accounts[i].config.label.clone())
            .unwrap_or_else(|| account_id.to_owned());
        let more = match lines.len() {
            1 => String::new(),
            n => format!(" (and {} more)", n - 1),
        };
        self.set_status_error(format!("{label}: {last}{more}"));
    }

    fn account_client(&self, account_id: &str) -> Option<JmapClient> {
        let idx = self.account_index(account_id)?;
        self.accounts[idx].client.clone()
    }
}

#[cfg(test)]
mod tests;
