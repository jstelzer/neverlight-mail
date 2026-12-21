//! Sorting rules (#339, core `rules`): one set for every app and account,
//! kept in a message in whichever account holds it.
//!
//! Every connected account is looked at (core `load`) when the app starts,
//! on each refresh and after a reconnect, so another app's save is picked
//! up; core's `Looks` settles the home. Every email sync sorts what it found
//! created (core `sort_created`): the active account's (`spawn_synced_page`,
//! in a task of its own that the folder lane can't abort, since a sync
//! reports what it created once) and, while there are rules, another
//! account's after a change there (`sort_new_mail`). Syncs wait until every
//! connected account has been looked at once, so mail that came while the
//! app was closed is sorted too. `S` edits them (`panel.rs`, `editing.rs`).

mod editing;
mod panel;

use neverlight_mail_core::error::Failure;
use neverlight_mail_core::models::Folder;
use neverlight_mail_core::rules::{self, Found, Looks, RuleSet, Version, Watcher};

pub use editing::Choices;
pub use panel::{Ask, PanelStep, Place, Row, RulesPanel, rows};

use super::{App, BgResult};

/// The rules across the accounts (core `Looks`, by account id) and the
/// panel.
#[derive(Default)]
pub struct SortingRules {
    pub looks: Looks<String>,
    /// `S`'s panel, while open.
    pub panel: Option<RulesPanel>,
}

pub enum RulesResult {
    /// What an account holds (core `load`).
    Looked {
        account_id: String,
        result: Result<Found, Failure>,
    },
    /// What sorting an account's new mail couldn't do; a failed sync of
    /// another account.
    Sorted {
        account_id: String,
        result: Result<Vec<String>, Failure>,
    },
    /// The accounts and folders the panel offers.
    Choices(Choices),
    Saved {
        account_id: String,
        set: RuleSet,
        result: Result<Version, String>,
    },
}

/// `folders` less the rules' own (core `is_rules_folder`): it isn't mail to
/// show.
pub(super) fn without_rules_folder(mut folders: Vec<Folder>) -> Vec<Folder> {
    folders.retain(|f| !rules::is_rules_folder(&f.name, f.parent_id.as_deref(), f.role.as_deref()));
    folders
}

impl App {
    /// For an email sync: the rules, once settled.
    pub(super) fn rules_watcher(&self) -> Watcher {
        self.rules.looks.watcher()
    }

    /// Look at every connected account; settled at once when none is.
    pub(super) fn look_for_rules_everywhere(&mut self) {
        for account_idx in 0..self.accounts.len() {
            self.look_for_rules(account_idx);
        }
        self.settle_rules();
    }

    pub(super) fn look_for_rules(&self, account_idx: usize) {
        let Some(account) = self.accounts.get(account_idx) else {
            return;
        };
        let Some(client) = account.client.clone() else {
            return;
        };
        let account_id = account.config.id.clone();
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let result = rules::load(&client).await.map_err(Failure::from);
            let _ = tx.send(BgResult::Rules(RulesResult::Looked { account_id, result }));
        });
    }

    pub(super) fn apply_rules(&mut self, result: RulesResult) {
        match result {
            RulesResult::Looked { account_id, result } => {
                let Some(account_idx) = self.account_idx_by_id(&account_id) else {
                    return;
                };
                if let Err(e) = &result {
                    let label = &self.accounts[account_idx].config.label;
                    log::warn!("Looking for sorting rules in '{label}' failed: {e}");
                }
                self.rules
                    .looks
                    .take(account_id, result.map_err(|e| e.message));
                self.settle_rules();
                self.rules_found_again();
            }
            RulesResult::Sorted { account_id, result } => {
                self.report_sorting(&account_id, result);
            }
            RulesResult::Choices(choices) => self.rules_choices(choices),
            RulesResult::Saved {
                account_id,
                set,
                result,
            } => self.rules_saved(account_id, set, result),
        }
    }

    /// Give syncs the rules once every connected account has been looked
    /// at, and again after each look. The first time, another account's
    /// mail from while the app was closed is sorted.
    fn settle_rules(&mut self) {
        let waiting = self
            .accounts
            .iter()
            .any(|a| a.client.is_some() && !self.rules.looks.looked_at(&a.config.id));
        if waiting {
            return;
        }
        let first = !self.rules.looks.published();
        self.rules.looks.publish();
        if first {
            self.sort_other_accounts();
        }
    }

    /// Sort new mail in every account but the active one, whose own syncs
    /// sort it.
    pub(super) fn sort_other_accounts(&self) {
        for account_idx in 0..self.accounts.len() {
            self.sort_new_mail(account_idx);
        }
    }

    /// Something changed in an account that isn't active: while there are
    /// rules, sync its mail and sort what came.
    pub(super) fn sort_new_mail(&self, account_idx: usize) {
        if account_idx == self.active_account || self.rules.looks.settled().runs().is_none() {
            return;
        }
        let Some(account) = self.accounts.get(account_idx) else {
            return;
        };
        let Some(client) = account.client.clone() else {
            return;
        };
        let account_id = account.config.id.clone();
        let cache = self.cache.clone();
        let watcher = self.rules_watcher();
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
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
            let _ = tx.send(BgResult::Rules(RulesResult::Sorted { account_id, result }));
        });
    }

    /// What sorting couldn't do, on the status line.
    fn report_sorting(&mut self, account_id: &str, result: Result<Vec<String>, Failure>) {
        let Some(account_idx) = self.account_idx_by_id(account_id) else {
            return;
        };
        let label = self.accounts[account_idx].config.label.clone();
        match result {
            Ok(lines) => {
                for line in &lines {
                    log::warn!("'{label}': {line}");
                }
                if let Some(last) = lines.last() {
                    self.status = format!("{label}: {last}");
                }
            }
            Err(e) => {
                log::error!("Syncing '{label}' to sort its new mail failed: {e}");
                self.status = format!("{label}: can't sort new mail: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests;
