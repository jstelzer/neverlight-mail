//! The sorting rules' editor: a copy of the rules (`draft`) edited in the
//! dialog, checked by core (`problem_lines`) and saved over what was loaded.
//! A save another app beat is refused (core `SaveError::Changed`): the
//! accounts are looked at again and the edit is kept.

use cosmic::app::Task;
use neverlight_mail_core::account_identity::ServerIdentity;
use neverlight_mail_core::config::AccountId;
use neverlight_mail_core::rules::{
    self, Action, Condition, Rule, RuleSet, Scope, SenderCheck, Settled, Text, Version, When,
};

use super::RulesMsg;
use crate::app::{AppModel, Message};

pub const FIELDS: [&str; 5] = [
    "From",
    "To or Cc",
    "Subject",
    "List-Id",
    "Sender is in contacts",
];
pub const TESTS: [&str; 2] = ["contains", "is"];
pub const WHENS: [&str; 2] = ["All conditions hold", "Any condition holds"];
pub const KINDS: [&str; 4] = ["Move to", "Mark read", "Star", "Stop (no later rule)"];

/// An account rules can name: one connected here, by its server's names.
#[derive(Debug, Clone)]
pub struct Choice {
    pub account_id: AccountId,
    pub identity: ServerIdentity,
    /// The folders a move can go to (not the Inbox), as listed.
    pub folder_labels: Vec<String>,
    pub folder_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveState {
    Idle,
    Saving,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shift {
    Up,
    Down,
}

#[derive(Debug, Clone)]
pub enum Edit {
    AddRule,
    RemoveRule(usize),
    MoveRule(usize, Shift),
    Name(usize, String),
    Scope(usize, usize),
    When(usize, usize),
    AddCondition(usize),
    RemoveCondition(usize, usize),
    Field(usize, usize, usize),
    Test(usize, usize, usize),
    Value(usize, usize, String),
    Verified(usize, usize, bool),
    AddAction(usize),
    RemoveAction(usize, usize),
    Kind(usize, usize, usize),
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
            Scope::Account { .. } => {
                let identity = identity_of(scope)?;
                self.choices
                    .iter()
                    .position(|c| c.identity == identity)
                    .map(|i| i + 1)
            }
        }
    }

    /// The account a rule for `scope` moves within.
    pub fn choice_for(&self, scope: &Scope) -> Option<&Choice> {
        let identity = identity_of(scope)?;
        self.choices.iter().find(|c| c.identity == identity)
    }

    /// Make one edit. Out-of-range places do nothing.
    pub fn apply(&mut self, edit: Edit) {
        if let Edit::AddRule = edit {
            let number = self.draft.rules.len() + 1;
            self.draft.rules.push(new_rule(number));
            return;
        }
        if let Edit::Home(i) = edit {
            self.new_home = i;
            return;
        }
        if let Edit::Revert = edit {
            self.draft = self.base.clone();
            return;
        }
        if let Edit::Scope(r, i) = edit {
            let scope = match i {
                0 => Some(Scope::AllAccounts),
                i => self.choices.get(i - 1).map(|c| Scope::Account {
                    username: c.identity.username.clone(),
                    account_id: c.identity.account_id.clone(),
                }),
            };
            if let (Some(rule), Some(scope)) = (self.draft.rules.get_mut(r), scope) {
                // A folder belongs to one account.
                for action in &mut rule.actions {
                    if let Action::Move { mailbox } = action {
                        mailbox.clear();
                    }
                }
                rule.scope = scope;
            }
            return;
        }
        if let Edit::Folder(r, a, i) = edit {
            let Some(rule) = self.draft.rules.get(r) else {
                return;
            };
            let Some(id) = self
                .choice_for(&rule.scope)
                .and_then(|c| c.folder_ids.get(i))
                .cloned()
            else {
                return;
            };
            if let Some(Action::Move { mailbox }) = self.draft.rules[r].actions.get_mut(a) {
                *mailbox = id;
            }
            return;
        }
        if let Edit::RemoveRule(r) = edit {
            if r < self.draft.rules.len() {
                self.draft.rules.remove(r);
            }
            return;
        }
        if let Edit::MoveRule(r, shift) = edit {
            let to = match shift {
                Shift::Up => r.checked_sub(1),
                Shift::Down => Some(r + 1),
            };
            if let Some(to) =
                to.filter(|to| *to < self.draft.rules.len() && r < self.draft.rules.len())
            {
                self.draft.rules.swap(r, to);
            }
            return;
        }
        let Some(rule) = rule_at(&mut self.draft, &edit) else {
            return;
        };
        edit_rule(rule, edit);
    }
}

fn rule_at<'a>(set: &'a mut RuleSet, edit: &Edit) -> Option<&'a mut Rule> {
    let r = match edit {
        Edit::Name(r, _)
        | Edit::When(r, _)
        | Edit::AddCondition(r)
        | Edit::RemoveCondition(r, _)
        | Edit::Field(r, ..)
        | Edit::Test(r, ..)
        | Edit::Value(r, ..)
        | Edit::Verified(r, ..)
        | Edit::AddAction(r)
        | Edit::RemoveAction(r, _)
        | Edit::Kind(r, ..) => *r,
        _ => return None,
    };
    set.rules.get_mut(r)
}

/// An edit within one rule.
fn edit_rule(rule: &mut Rule, edit: Edit) {
    match edit {
        Edit::Name(_, name) => rule.name = name,
        Edit::When(_, i) => rule.when = if i == 1 { When::Any } else { When::All },
        Edit::AddCondition(_) => rule.conditions.push(from_contains("")),
        Edit::RemoveCondition(_, c) if c < rule.conditions.len() => {
            rule.conditions.remove(c);
        }
        Edit::AddAction(_) => rule.actions.push(Action::MarkRead),
        Edit::RemoveAction(_, a) if a < rule.actions.len() => {
            rule.actions.remove(a);
        }
        Edit::Field(_, c, field) => {
            if let Some(condition) = rule.conditions.get_mut(c) {
                *condition = with_field(condition, field);
            }
        }
        Edit::Test(_, c, test) => {
            if let Some(text) = rule.conditions.get_mut(c).and_then(text_mut) {
                let value = text.value().to_owned();
                *text = if test == 1 {
                    Text::Is(value)
                } else {
                    Text::Contains(value)
                };
            }
        }
        Edit::Value(_, c, value) => {
            if let Some(text) = rule.conditions.get_mut(c).and_then(text_mut) {
                *text = match text {
                    Text::Is(_) => Text::Is(value),
                    Text::Contains(_) => Text::Contains(value),
                };
            }
        }
        Edit::Verified(_, c, on) => {
            if let Some(Condition::From { check, .. }) = rule.conditions.get_mut(c) {
                *check = if on {
                    SenderCheck::DmarcPass
                } else {
                    SenderCheck::None
                };
            }
        }
        Edit::Kind(_, a, kind) => {
            if let Some(action) = rule.actions.get_mut(a) {
                *action = match kind {
                    0 => Action::Move {
                        mailbox: String::new(),
                    },
                    1 => Action::MarkRead,
                    2 => Action::Star,
                    _ => Action::Stop,
                };
            }
        }
        _ => {}
    }
}

fn new_rule(number: usize) -> Rule {
    Rule {
        id: rules::new_rule_id(),
        name: format!("Rule {number}"),
        scope: Scope::AllAccounts,
        when: When::All,
        conditions: vec![from_contains("")],
        actions: vec![Action::MarkRead],
    }
}

fn from_contains(value: &str) -> Condition {
    Condition::From {
        text: Text::Contains(value.to_owned()),
        check: SenderCheck::None,
    }
}

fn identity_of(scope: &Scope) -> Option<ServerIdentity> {
    match scope {
        Scope::AllAccounts => None,
        Scope::Account {
            username,
            account_id,
        } => Some(ServerIdentity {
            username: username.clone(),
            account_id: account_id.clone(),
        }),
    }
}

pub fn field_index(condition: &Condition) -> usize {
    match condition {
        Condition::From { .. } => 0,
        Condition::To { .. } => 1,
        Condition::Subject { .. } => 2,
        Condition::ListId { .. } => 3,
        Condition::SenderInContacts => 4,
    }
}

pub fn text_of(condition: &Condition) -> Option<&Text> {
    match condition {
        Condition::From { text, .. }
        | Condition::To { text }
        | Condition::Subject { text }
        | Condition::ListId { text } => Some(text),
        Condition::SenderInContacts => None,
    }
}

fn text_mut(condition: &mut Condition) -> Option<&mut Text> {
    match condition {
        Condition::From { text, .. }
        | Condition::To { text }
        | Condition::Subject { text }
        | Condition::ListId { text } => Some(text),
        Condition::SenderInContacts => None,
    }
}

/// `condition` as another field, keeping its text.
fn with_field(condition: &Condition, field: usize) -> Condition {
    let text = text_of(condition)
        .cloned()
        .unwrap_or_else(|| Text::Contains(String::new()));
    match field {
        0 => Condition::From {
            text,
            check: SenderCheck::None,
        },
        1 => Condition::To { text },
        2 => Condition::Subject { text },
        3 => Condition::ListId { text },
        _ => Condition::SenderInContacts,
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
                self.rules.saved(account_id, set.clone(), version);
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
