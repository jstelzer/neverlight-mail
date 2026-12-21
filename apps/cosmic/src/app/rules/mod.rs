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

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use cosmic::app::Task;
use neverlight_mail_core::account_identity::ServerIdentity;
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::config::AccountId;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::models::Folder;
use neverlight_mail_core::rules::{self, Found, RuleSet, Run, Settled, Version};
use neverlight_mail_core::store::CacheHandle;
use neverlight_mail_core::sync::EmailChanges;
use tokio::sync::watch;

pub use editor::{Edit, RulesDialog};

use super::{AppModel, ConnectionState, Message};

/// How long a sync waits for the first look at every account before it
/// goes on unsorted.
const SETTLE_WAIT: Duration = Duration::from_secs(30);

/// The rules every sync runs, once known.
#[derive(Debug, Clone)]
pub enum RulesNow {
    /// Not every connecting account has been looked at yet.
    Unsettled,
    /// These, or none.
    Settled(Option<Arc<RuleSet>>),
}

pub struct SortingRules {
    /// What each account held at its last look.
    found: HashMap<AccountId, Found>,
    /// Each account whose last look failed, and why.
    failed: HashMap<AccountId, String>,
    now: watch::Sender<RulesNow>,
    /// The editor, while open.
    pub(in crate::app) dialog: Option<RulesDialog>,
}

impl Default for SortingRules {
    fn default() -> Self {
        Self {
            found: HashMap::new(),
            failed: HashMap::new(),
            now: watch::Sender::new(RulesNow::Unsettled),
            dialog: None,
        }
    }
}

impl SortingRules {
    /// Where the rules are, from the last looks.
    pub fn settled(&self) -> Settled<AccountId> {
        rules::settle(self.found.iter().map(|(id, f)| (id.clone(), f.clone())))
    }

    /// The version a save in `account` replaces: none for an account never
    /// looked at or holding a newer format.
    pub fn version_in(&self, account: &str) -> Option<Version> {
        match self.found.get(account)? {
            Found::Nothing(version)
            | Found::Rules { version, .. }
            | Found::Unreadable { version, .. } => Some(version.clone()),
            Found::Newer { .. } => None,
        }
    }

    /// Why each failed look failed, by account.
    pub fn failures(&self) -> impl Iterator<Item = (&AccountId, &String)> {
        self.failed.iter()
    }

    pub fn looked_at(&self, account: &str) -> bool {
        self.found.contains_key(account) || self.failed.contains_key(account)
    }

    pub fn receiver(&self) -> watch::Receiver<RulesNow> {
        self.now.subscribe()
    }

    fn publish(&self) {
        let runs = self.settled().runs().cloned().map(Arc::new);
        self.now.send_replace(RulesNow::Settled(runs));
    }

    /// Take a look's result. A failed look keeps what the account held
    /// before, so a home that can't be read for a moment keeps its rules.
    pub fn take(&mut self, account: AccountId, result: Result<Found, String>) {
        match result {
            Ok(found) => {
                self.failed.remove(&account);
                self.found.insert(account, found);
            }
            Err(why) => {
                self.failed.insert(account, why);
            }
        }
    }

    /// After a save in `account`.
    pub fn saved(&mut self, account: AccountId, set: RuleSet, version: Version) {
        self.failed.remove(&account);
        self.found.insert(account, Found::Rules { set, version });
        self.publish();
    }

    pub fn forget(&mut self, account: &str) {
        self.found.remove(account);
        self.failed.remove(account);
    }
}

/// `folders` less the rules' own (core `is_rules_folder`): it isn't mail to
/// show.
pub(in crate::app) fn without_rules_folder(mut folders: Vec<Folder>) -> Vec<Folder> {
    folders.retain(|f| !rules::is_rules_folder(&f.name, f.parent_id.as_deref(), f.role.as_deref()));
    folders
}

/// The rules once settled, or none if that takes longer than `SETTLE_WAIT`.
async fn settled_rules(mut now: watch::Receiver<RulesNow>) -> Option<Arc<RuleSet>> {
    let wait = now.wait_for(|now| matches!(now, RulesNow::Settled(_)));
    match tokio::time::timeout(SETTLE_WAIT, wait).await {
        Ok(Ok(now)) => match &*now {
            RulesNow::Settled(rules) => rules.clone(),
            RulesNow::Unsettled => None,
        },
        _ => {
            log::warn!("Sorting rules not found in time: this sync sorts nothing");
            None
        }
    }
}

/// Sort the mail a sync found created; a line for each message the rules
/// couldn't change, or for the run's failure.
pub(in crate::app) async fn sort_created(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    changes: &EmailChanges,
    now: watch::Receiver<RulesNow>,
) -> Vec<String> {
    let EmailChanges::Applied { created, .. } = changes else {
        return Vec::new();
    };
    if created.is_empty() {
        return Vec::new();
    }
    let Some(set) = settled_rules(now).await else {
        return Vec::new();
    };
    let identity = ServerIdentity::of_client(client);
    let run = Run {
        client,
        cache,
        account_id,
        identity: &identity,
        rules: &set,
    };
    match rules::sort_new(&run, created).await {
        Ok(sorted) => sorted
            .failed
            .into_iter()
            .map(|n| format!("A sorting rule couldn't change a message: {}", n.why))
            .collect(),
        Err(e) => vec![format!("Sorting new mail failed: {e}")],
    }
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
                self.rules.take(account_id, result.map_err(|e| e.message));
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
            !self.rules.looked_at(&a.config.id)
                && matches!(
                    a.conn_state,
                    ConnectionState::Connecting
                        | ConnectionState::Syncing
                        | ConnectionState::Connected
                )
        });
        if !waiting {
            self.rules.publish();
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
        let now = self.rules.receiver();
        let account_id = account_id.to_owned();
        cosmic::task::future(async move {
            if settled_rules(now.clone()).await.is_none() {
                return Message::Noop;
            }
            let result =
                match neverlight_mail_core::sync::sync_email_changes(&client, &cache, &account_id)
                    .await
                {
                    Ok(changes) => {
                        Ok(sort_created(&client, &cache, &account_id, &changes, now).await)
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
