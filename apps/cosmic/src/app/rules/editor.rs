//! The sorting rules' editor: a copy of the rules (`draft`) edited in the
//! dialog with core's edits (`rules::edit`), checked by core
//! (`problem_lines`) and saved over what was loaded. A save another app beat
//! is refused (core `SaveError::Changed`): the accounts are looked at again
//! and the edit is kept.

use cosmic::app::Task;
use neverlight_mail_core::account_identity::ServerIdentity;
use neverlight_mail_core::config::AccountId;
use neverlight_mail_core::rules::{self, RuleSet, Scope, Settled, Version};

use super::RulesMsg;
use crate::app::{AppModel, Message};

/// An account rules can name: one connected here, by its server's names.
#[derive(Debug, Clone)]
pub struct Choice {
    pub account_id: AccountId,
    pub identity: ServerIdentity,
    /// The folders a move can go to (not the Inbox), as listed.
    pub folder_labels: Vec<String>,
    pub folder_ids: Vec<String>,
}

impl Choice {
    fn scope(&self) -> Scope {
        Scope::Account {
            username: self.identity.username.clone(),
            account_id: self.identity.account_id.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveState {
    Idle,
    Saving,
    Failed(String),
}

/// A change in the dialog: core's, or one by a dropdown's place.
#[derive(Debug, Clone)]
pub enum Edit {
    Rule(rules::Edit),
    /// A rule's account: 0 every account, then each choice.
    Scope(usize, usize),
    /// A move's folder, by its place in the rule's account's list.
    Folder(usize, usize, usize),
    /// Where a first save keeps them (an index into `choices`).
    Home(usize),
    Revert,
}

pub struct RulesDialog {
    pub draft: RuleSet,
    /// What the draft started from.
    pub base: RuleSet,
    pub choices: Vec<Choice>,
    /// "Every account", then each choice's label.
    pub scope_labels: Vec<String>,
    /// Each choice's label.
    pub home_labels: Vec<String>,
    pub new_home: usize,
    pub saving: SaveState,
}

impl RulesDialog {
    pub fn new(base: RuleSet, choices: Vec<(Choice, String)>) -> Self {
        let home_labels: Vec<String> = choices.iter().map(|(_, l)| l.clone()).collect();
        let scope_labels = std::iter::once("Every account".to_owned())
            .chain(home_labels.iter().cloned())
            .collect();
        Self {
            draft: base.clone(),
            base,
            choices: choices.into_iter().map(|(c, _)| c).collect(),
            scope_labels,
            home_labels,
            new_home: 0,
            saving: SaveState::Idle,
        }
    }

    pub fn edited(&self) -> bool {
        self.draft != self.base
    }

    /// The scope dropdown's place for `scope`: none for an account not
    /// connected here.
    pub fn scope_index(&self, scope: &Scope) -> Option<usize> {
        match scope {
            Scope::AllAccounts => Some(0),
            Scope::Account { .. } => self
                .choices
                .iter()
                .position(|c| c.scope() == *scope)
                .map(|i| i + 1),
        }
    }

    /// The account a rule for `scope` moves within.
    pub fn choice_for(&self, scope: &Scope) -> Option<&Choice> {
        self.choices.iter().find(|c| c.scope() == *scope)
    }

    /// Make one edit. Out-of-range places do nothing.
    pub fn apply(&mut self, edit: Edit) {
        let edit = match edit {
            Edit::Rule(edit) => edit,
            Edit::Scope(r, 0) => rules::Edit::Scope(r, Scope::AllAccounts),
            Edit::Scope(r, i) => {
                let Some(choice) = self.choices.get(i - 1) else {
                    return;
                };
                rules::Edit::Scope(r, choice.scope())
            }
            Edit::Folder(r, a, i) => {
                let Some(id) = self
                    .draft
                    .rules
                    .get(r)
                    .and_then(|rule| self.choice_for(&rule.scope))
                    .and_then(|c| c.folder_ids.get(i))
                    .cloned()
                else {
                    return;
                };
                rules::Edit::Folder(r, a, id)
            }
            Edit::Home(i) => {
                self.new_home = i;
                return;
            }
            Edit::Revert => {
                self.draft = self.base.clone();
                return;
            }
        };
        rules::edit(&mut self.draft, edit);
    }
}

impl AppModel {
    pub(in crate::app) fn open_rules(&mut self) -> Task<Message> {
        let choices = self
            .accounts
            .iter()
            .filter_map(|account| {
                let client = account.client.as_ref()?;
                let (folder_labels, folder_ids) = account
                    .folders
                    .iter()
                    .filter(|f| f.role.as_deref() != Some("inbox"))
                    .map(|f| (f.path.clone(), f.mailbox_id.clone()))
                    .unzip();
                let choice = Choice {
                    account_id: account.config.id.clone(),
                    identity: ServerIdentity::of_client(client),
                    folder_labels,
                    folder_ids,
                };
                Some((choice, account.config.label.clone()))
            })
            .collect();
        let base = self.rules.settled().runs().cloned().unwrap_or_default();
        self.settings_dialog = crate::app::SettingsDialog::Hidden;
        self.rules.dialog = Some(RulesDialog::new(base, choices));
        let ids: Vec<AccountId> = self.accounts.iter().map(|a| a.config.id.clone()).collect();
        Task::batch(ids.iter().map(|id| self.look_for_rules(id)))
    }

    pub(super) fn edit_rules(&mut self, edit: Edit) {
        if let Some(dialog) = &mut self.rules.dialog {
            dialog.apply(edit);
        }
    }

    /// The accounts were looked at again: Revert goes back to what's there
    /// now, and an editor not yet edited shows it.
    pub(super) fn rules_found_again(&mut self) {
        let now = self.rules.settled().runs().cloned().unwrap_or_default();
        let Some(dialog) = &mut self.rules.dialog else {
            return;
        };
        if !dialog.edited() {
            dialog.draft = now.clone();
        }
        dialog.base = now;
    }

    /// The account a save goes to, and the version it replaces.
    pub(in crate::app) fn rules_target(&self) -> Result<(AccountId, Version), String> {
        let Some(dialog) = &self.rules.dialog else {
            return Err("The editor is closed".into());
        };
        let home = match self.rules.settled() {
            Settled::Home(home, _) => home,
            Settled::NoRules => dialog
                .choices
                .get(dialog.new_home)
                .map(|c| c.account_id.clone())
                .ok_or("No account is connected to keep the rules in")?,
            Settled::Several(_) => return Err("More than one account holds sorting rules".into()),
        };
        let version = self
            .rules
            .looks
            .version_in(&home)
            .ok_or("Those rules were saved by a newer Neverlight Mail")?;
        Ok((home, version))
    }

    pub(super) fn save_rules(&mut self) -> Task<Message> {
        let target = self.rules_target();
        let Some(dialog) = &mut self.rules.dialog else {
            return Task::none();
        };
        if dialog.saving == SaveState::Saving {
            return Task::none();
        }
        let (home, version) = match target {
            Ok(target) => target,
            Err(why) => {
                dialog.saving = SaveState::Failed(why);
                return Task::none();
            }
        };
        let Some(client) = self
            .accounts
            .iter()
            .find(|a| a.config.id == home)
            .and_then(|a| a.client.clone())
        else {
            dialog.saving = SaveState::Failed("That account isn't connected".into());
            return Task::none();
        };
        dialog.saving = SaveState::Saving;
        let set = dialog.draft.clone();
        cosmic::task::future(async move {
            let result = rules::save(&client, &version, &set)
                .await
                .map_err(|e| e.to_string());
            Message::Rules(RulesMsg::Saved {
                account_id: home,
                set,
                result,
            })
        })
    }

    pub(super) fn rules_saved(
        &mut self,
        account_id: AccountId,
        set: RuleSet,
        result: Result<Version, String>,
    ) -> Task<Message> {
        match result {
            Ok(version) => {
                self.rules.looks.saved(account_id, set.clone(), version);
                if let Some(dialog) = &mut self.rules.dialog {
                    dialog.saving = SaveState::Idle;
                    dialog.base = set;
                }
                self.status_message = "Sorting rules saved".into();
                Task::none()
            }
            Err(why) => {
                if let Some(dialog) = &mut self.rules.dialog {
                    dialog.saving = SaveState::Failed(why);
                }
                // Another app may have saved first: show what's there now.
                let ids: Vec<AccountId> =
                    self.accounts.iter().map(|a| a.config.id.clone()).collect();
                Task::batch(ids.iter().map(|id| self.look_for_rules(id)))
            }
        }
    }
}
