//! The sorting rules (#339) for Swift: core's `rules`. A session keeps the
//! rules Swift gives it (`use_rules`) and runs them on the mail its own sync
//! finds new (`session.rs`), keeping what failed for `take_sort_report`.
//! Until Swift has said what the rules are, new mail waits for a later
//! sync (#388).

use std::sync::{Arc, Mutex};

use neverlight_mail_core::account_identity::ServerIdentity;
use neverlight_mail_core::rules::{
    self, Action, Condition, Found, Rule, RuleSet, Rules, Run, SaveError, Scope, SenderCheck, Text,
    Version, When,
};

use super::declarations::{
    FfiActionKind, FfiCondition, FfiConditionField, FfiRuleAction, FfiRuleHead, FfiRuleScope,
    FfiRuleWhen, FfiRulesState, FfiSenderCheck, FfiTextTest,
};
use super::error::guarded;
use super::ffi::FfiError;
use super::types::FfiJmapSession;

/// The rules a session runs, and what running them failed to do.
#[derive(Default)]
pub(crate) struct SessionRules {
    rules: Mutex<Rules>,
    report: Mutex<Vec<String>>,
}

/// Rules as loaded or saved: what was found, and the version a save starts
/// from.
pub struct FfiRules {
    found: Found,
}

impl FfiRules {
    fn set(&self) -> Option<&RuleSet> {
        match &self.found {
            Found::Rules { set, .. } => Some(set),
            _ => None,
        }
    }

    fn rule(&self, rule: u32) -> Option<&Rule> {
        self.set()?.rules.get(rule as usize)
    }

    fn version(&self) -> Option<&Version> {
        match &self.found {
            Found::Nothing(version)
            | Found::Rules { version, .. }
            | Found::Unreadable { version, .. } => Some(version),
            Found::Newer { .. } => None,
        }
    }

    pub fn rules_state(&self) -> FfiRulesState {
        match &self.found {
            Found::Nothing(_) => FfiRulesState::Nothing,
            Found::Rules { .. } => FfiRulesState::Rules,
            Found::Unreadable { why, .. } => FfiRulesState::Unreadable { why: why.clone() },
            Found::Newer { format } => FfiRulesState::Newer { format: *format },
        }
    }

    pub fn rule_count(&self) -> u32 {
        self.set().map_or(0, |s| s.rules.len() as u32)
    }

    /// A rule out of range: a blank head.
    pub fn rule_head(&self, rule: u32) -> FfiRuleHead {
        let Some(rule) = self.rule(rule) else {
            return FfiRuleHead {
                id: String::new(),
                name: String::new(),
                scope: FfiRuleScope::AllAccounts,
                when: FfiRuleWhen::AllHold,
            };
        };
        FfiRuleHead {
            id: rule.id.clone(),
            name: rule.name.clone(),
            scope: match &rule.scope {
                Scope::AllAccounts => FfiRuleScope::AllAccounts,
                Scope::Account {
                    username,
                    account_id,
                } => FfiRuleScope::Account {
                    username: username.clone(),
                    account_id: account_id.clone(),
                },
            },
            when: match rule.when {
                When::All => FfiRuleWhen::AllHold,
                When::Any => FfiRuleWhen::AnyHolds,
            },
        }
    }

    pub fn condition_count(&self, rule: u32) -> u32 {
        self.rule(rule).map_or(0, |r| r.conditions.len() as u32)
    }

    /// Out of range: a blank subject test.
    pub fn condition(&self, rule: u32, index: u32) -> FfiCondition {
        let found = self
            .rule(rule)
            .and_then(|r| r.conditions.get(index as usize));
        let (field, text, check) = match found {
            Some(Condition::From { text, check }) => (FfiConditionField::From, Some(text), *check),
            Some(Condition::To { text }) => (FfiConditionField::To, Some(text), SenderCheck::None),
            Some(Condition::ListId { text }) => {
                (FfiConditionField::ListId, Some(text), SenderCheck::None)
            }
            Some(Condition::SenderInContacts) => {
                (FfiConditionField::SenderInContacts, None, SenderCheck::None)
            }
            Some(Condition::Subject { text }) => {
                (FfiConditionField::Subject, Some(text), SenderCheck::None)
            }
            None => (FfiConditionField::Subject, None, SenderCheck::None),
        };
        FfiCondition {
            field,
            test: match text {
                Some(Text::Is(_)) => FfiTextTest::Is,
                _ => FfiTextTest::Contains,
            },
            value: text.map(|t| t.value().to_owned()).unwrap_or_default(),
            check: match check {
                SenderCheck::None => FfiSenderCheck::None,
                SenderCheck::DmarcPass => FfiSenderCheck::DmarcPass,
            },
        }
    }

    pub fn action_count(&self, rule: u32) -> u32 {
        self.rule(rule).map_or(0, |r| r.actions.len() as u32)
    }

    /// Out of range: Stop.
    pub fn action(&self, rule: u32, index: u32) -> FfiRuleAction {
        let found = self.rule(rule).and_then(|r| r.actions.get(index as usize));
        let (kind, mailbox) = match found {
            Some(Action::Move { mailbox }) => (FfiActionKind::Move, mailbox.clone()),
            Some(Action::MarkRead) => (FfiActionKind::MarkRead, String::new()),
            Some(Action::Star) => (FfiActionKind::Star, String::new()),
            Some(Action::Stop) | None => (FfiActionKind::Stop, String::new()),
        };
        FfiRuleAction { kind, mailbox }
    }
}

/// An edited set, built rule by rule.
#[derive(Default)]
pub struct FfiRuleSetBuilder {
    set: RuleSet,
}

pub fn ffi_rule_set_builder() -> FfiRuleSetBuilder {
    FfiRuleSetBuilder::default()
}

impl FfiRuleSetBuilder {
    pub fn add_rule(&mut self, head: FfiRuleHead) {
        let id = match head.id.trim() {
            "" => rules::new_rule_id(),
            id => id.to_owned(),
        };
        self.set.rules.push(Rule {
            id,
            name: head.name,
            scope: match head.scope {
                FfiRuleScope::AllAccounts => Scope::AllAccounts,
                FfiRuleScope::Account {
                    username,
                    account_id,
                } => Scope::Account {
                    username,
                    account_id,
                },
            },
            when: match head.when {
                FfiRuleWhen::AllHold => When::All,
                FfiRuleWhen::AnyHolds => When::Any,
            },
            conditions: Vec::new(),
            actions: Vec::new(),
        });
    }

    /// With no rule added yet, nothing.
    pub fn add_condition(&mut self, condition: FfiCondition) {
        let Some(rule) = self.set.rules.last_mut() else {
            return;
        };
        let text = match condition.test {
            FfiTextTest::Is => Text::Is(condition.value),
            FfiTextTest::Contains => Text::Contains(condition.value),
        };
        rule.conditions.push(match condition.field {
            FfiConditionField::From => Condition::From {
                text,
                check: match condition.check {
                    FfiSenderCheck::None => SenderCheck::None,
                    FfiSenderCheck::DmarcPass => SenderCheck::DmarcPass,
                },
            },
            FfiConditionField::To => Condition::To { text },
            FfiConditionField::Subject => Condition::Subject { text },
            FfiConditionField::ListId => Condition::ListId { text },
            FfiConditionField::SenderInContacts => Condition::SenderInContacts,
        });
    }

    /// With no rule added yet, nothing.
    pub fn add_action(&mut self, action: FfiRuleAction) {
        let Some(rule) = self.set.rules.last_mut() else {
            return;
        };
        rule.actions.push(match action.kind {
            FfiActionKind::Move => Action::Move {
                mailbox: action.mailbox,
            },
            FfiActionKind::MarkRead => Action::MarkRead,
            FfiActionKind::Star => Action::Star,
            FfiActionKind::Stop => Action::Stop,
        });
    }

    pub fn builder_problems(&self) -> Vec<String> {
        rules::problem_lines(&self.set)
    }
}

/// Each problem as a line naming its rule.
pub fn ffi_is_rules_folder(name: String, parent_id: String, role: String) -> bool {
    rules::is_rules_folder(&name, Some(&parent_id), Some(&role))
}

/// Two rules using every field and action, for the boundary tests.
pub fn ffi_fixture_rules() -> FfiRules {
    let rule = |id: &str, scope, conditions, actions| Rule {
        id: id.into(),
        name: format!("Fixture {id}"),
        scope,
        when: When::All,
        conditions,
        actions,
    };
    let set = RuleSet {
        rules: vec![
            rule(
                "r1",
                Scope::Account {
                    username: "me@example.com".into(),
                    account_id: "u1".into(),
                },
                vec![
                    Condition::From {
                        text: Text::Is("billing@bank.example".into()),
                        check: SenderCheck::DmarcPass,
                    },
                    Condition::To {
                        text: Text::Contains("me".into()),
                    },
                ],
                vec![
                    Action::Move {
                        mailbox: "m-bank".into(),
                    },
                    Action::Stop,
                ],
            ),
            rule(
                "r2",
                Scope::AllAccounts,
                vec![
                    Condition::Subject {
                        text: Text::Contains("[announce]".into()),
                    },
                    Condition::ListId {
                        text: Text::Is("announce.example.org".into()),
                    },
                    Condition::SenderInContacts,
                ],
                vec![Action::MarkRead, Action::Star],
            ),
        ],
        ..RuleSet::default()
    };
    FfiRules {
        found: Found::Rules {
            set,
            version: Version::default(),
        },
    }
}

impl FfiJmapSession {
    pub async fn holds_rules(&self) -> Result<bool, FfiError> {
        guarded(async move { Ok(rules::holds_rules(&self.client).await?) }).await
    }

    pub async fn load_rules(&self) -> Result<FfiRules, FfiError> {
        guarded(async move {
            Ok(FfiRules {
                found: rules::load(&self.client).await?,
            })
        })
        .await
    }

    pub async fn save_rules(
        &self,
        base: &FfiRules,
        edited: &FfiRuleSetBuilder,
    ) -> Result<FfiRules, FfiError> {
        guarded(async move {
            let Some(version) = base.version() else {
                return Err("These rules are from a newer version of Neverlight Mail: \
                            update it to change them"
                    .into());
            };
            let saved = rules::save(&self.client, version, &edited.set)
                .await
                .map_err(|e| match e {
                    SaveError::Jmap(e) => FfiError::from(e),
                    SaveError::Problems(_) => rules::problem_lines(&edited.set).join("; ").into(),
                    changed @ SaveError::Changed => changed.to_string().into(),
                })?;
            Ok(FfiRules {
                found: Found::Rules {
                    set: edited.set.clone(),
                    version: saved,
                },
            })
        })
        .await
    }

    pub fn use_rules(&self, rules: &FfiRules) {
        let rules = match rules.set().filter(|s| !s.rules.is_empty()) {
            Some(set) => Rules::Run(Arc::new(set.clone())),
            None => Rules::NoRules,
        };
        *self
            .rules
            .rules
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = rules;
    }

    pub fn clear_rules(&self) {
        *self
            .rules
            .rules
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Rules::NoRules;
    }

    pub fn take_sort_report(&self) -> Vec<String> {
        std::mem::take(
            &mut *self
                .rules
                .report
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    pub fn server_username(&self) -> String {
        ServerIdentity::of_client(&self.client).username
    }

    pub fn server_account_id(&self) -> String {
        self.client.account_id.clone()
    }

    /// Run the rules on what a sync found new; what failed goes to the
    /// report, never the sync.
    pub(super) async fn sort_created(&self, created: &[String]) {
        let rules = self
            .rules
            .rules
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let Ok(cache) = self.cache() else {
            return;
        };
        let sorted = match rules {
            Rules::Unknown => return,
            Rules::NoRules => rules::skip_new(cache, &self.account_id, created)
                .await
                .map(|()| rules::Sorted::default()),
            Rules::Run(set) => {
                let identity = ServerIdentity::of_client(&self.client);
                let run = Run {
                    client: &self.client,
                    cache,
                    account_id: &self.account_id,
                    identity: &identity,
                    rules: &set,
                };
                rules::sort_new(&run, created).await
            }
        };
        let lines: Vec<String> = match sorted {
            Ok(sorted) => sorted
                .failed
                .iter()
                .map(|f| format!("A sorting rule couldn't change a message: {}", f.why))
                .collect(),
            Err(e) => vec![format!("Sorting new mail failed: {e}")],
        };
        self.rules
            .report
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend(lines);
    }
}

#[cfg(test)]
#[path = "rules_tests.rs"]
mod tests;
