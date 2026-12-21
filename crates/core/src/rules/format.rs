//! The sorting rules' format (#339): one set for every account, stored as
//! JSON in a message of its own in the home account (the store is its own
//! step). Every client runs the same rules, so the same message ends in the
//! same place whichever client sees it first: no condition reads anything a
//! client keeps for itself.
//!
//! The set names its `format`. A client that finds a newer one than
//! [`FORMAT`] neither runs nor overwrites it ([`Loaded::Newer`]); any field a
//! client doesn't know makes a set unreadable to it, so adding one means a
//! new format.
//!
//! A move names a mailbox by its ID, so renaming the folder doesn't break the
//! rule; mailbox IDs belong to one account, so a rule that moves applies only
//! to that account's mail ([`Scope::Account`]).

use serde::{Deserialize, Serialize};

/// The format this client reads and writes.
pub const FORMAT: u32 = 1;

/// Every rule, in the order they run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleSet {
    pub format: u32,
    pub rules: Vec<Rule>,
}

impl Default for RuleSet {
    fn default() -> Self {
        Self {
            format: FORMAT,
            rules: Vec::new(),
        }
    }
}

/// One rule: when its conditions hold, its actions apply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    /// Made by the client that adds the rule; never changes.
    pub id: String,
    pub name: String,
    pub scope: Scope,
    pub when: When,
    pub conditions: Vec<Condition>,
    pub actions: Vec<Action>,
}

/// Whose mail a rule applies to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Scope {
    AllAccounts,
    /// One account, as its server names it (`ServerIdentity`), the same in
    /// every client.
    Account {
        username: String,
        account_id: String,
    },
}

/// How a rule's conditions combine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    All,
    Any,
}

/// What a rule looks at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "field", rename_all = "snake_case")]
pub enum Condition {
    /// A From address (or its name, for `contains`). With
    /// `SenderCheck::DmarcPass`, only the one From address, which the
    /// account's mail server says came from its domain, and only what that
    /// vouches for: `is` the whole address, `contains` a domain (it or one
    /// under it), never a name.
    From {
        text: Text,
        check: SenderCheck,
    },
    /// A To or Cc address, or its name for `contains`.
    To {
        text: Text,
    },
    Subject {
        text: Text,
    },
    /// The `List-Id` header: `is` its id (inside the angle brackets),
    /// `contains` anywhere in it.
    ListId {
        text: Text,
    },
    /// The one From address is in the account's contacts.
    SenderInContacts,
}

/// A text test, case aside.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "test", content = "value", rename_all = "snake_case")]
pub enum Text {
    Is(String),
    Contains(String),
}

impl Text {
    /// The text looked for.
    pub fn value(&self) -> &str {
        match self {
            Self::Is(v) | Self::Contains(v) => v,
        }
    }
}

/// What a From condition asks of the sender check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SenderCheck {
    /// The address alone, which anyone can write.
    None,
    /// And a DMARC pass for its domain, recorded by the account's own mail
    /// server (`trust::Dmarc`): never on a server Neverlight can't read.
    DmarcPass,
}

/// What a rule does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    /// To this mailbox (its ID) in the rule's account.
    Move {
        mailbox: String,
    },
    MarkRead,
    Star,
    /// No later rule runs on the message.
    Stop,
}

/// A new rule's ID: random, so two clients adding rules at once can't pick
/// the same one.
pub fn new_rule_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// What a client made of a stored set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loaded {
    Rules(RuleSet),
    /// Written by a newer client: neither run nor overwritten.
    Newer {
        format: u32,
    },
    /// Not a set this client can read, and why: neither run nor overwritten
    /// without asking.
    Unreadable(String),
}

/// Read a stored set.
pub fn decode(json: &[u8]) -> Loaded {
    #[derive(Deserialize)]
    struct Head {
        format: u32,
    }
    let head: Head = match serde_json::from_slice(json) {
        Ok(head) => head,
        Err(e) => return Loaded::Unreadable(e.to_string()),
    };
    if head.format > FORMAT {
        return Loaded::Newer {
            format: head.format,
        };
    }
    if head.format < FORMAT {
        return Loaded::Unreadable(format!("format {} isn't one there was", head.format));
    }
    let stored: serde_json::Value = match serde_json::from_slice(json) {
        Ok(value) => value,
        Err(e) => return Loaded::Unreadable(e.to_string()),
    };
    let set: RuleSet = match serde_json::from_value(stored.clone()) {
        Ok(set) => set,
        Err(e) => return Loaded::Unreadable(e.to_string()),
    };
    // Every field is always written, so a set read whole writes back the
    // same; anything else holds a field this client doesn't know.
    if serde_json::to_value(&set).ok() != Some(stored) {
        return Loaded::Unreadable("it holds a field this version doesn't know".into());
    }
    Loaded::Rules(set)
}

/// A set as it's stored, if it has no problems.
pub fn encode(set: &RuleSet) -> Result<String, Vec<RuleProblem>> {
    let found = problems(set);
    if !found.is_empty() {
        return Err(found);
    }
    let mut json = serde_json::to_string_pretty(set).map_err(|_| Vec::new())?;
    json.push('\n');
    Ok(json)
}

/// Why a rule can't run, or a set can't be saved.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
    #[error("the rule has no ID")]
    NoId,
    #[error("another rule has the same ID")]
    SameId,
    #[error("the rule has no conditions")]
    NoConditions,
    #[error("the rule has no actions")]
    NoActions,
    #[error("a condition has no text to look for")]
    NoText,
    #[error("a move needs the rule to be for one account")]
    MoveInEveryAccount,
    #[error("a move names no folder")]
    NoFolder,
    #[error("the rule moves to more than one folder")]
    SeveralMoves,
}

/// A problem with the rule at `index` in the set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleProblem {
    pub index: usize,
    pub problem: Problem,
}

/// Everything wrong with a set, rule by rule. A rule with a problem doesn't
/// run (the others do), and a set with any isn't saved.
pub fn problems(set: &RuleSet) -> Vec<RuleProblem> {
    let mut found = Vec::new();
    for (index, rule) in set.rules.iter().enumerate() {
        let same_id = set.rules[..index].iter().any(|r| r.id == rule.id);
        let rule_problems = rule_problems(rule)
            .into_iter()
            .chain(same_id.then_some(Problem::SameId));
        found.extend(rule_problems.map(|problem| RuleProblem { index, problem }));
    }
    found
}

/// Each problem as a line a client shows: `Rule 2 (Bank): a move names no
/// folder`, the rule's place counted from one.
pub fn problem_lines(set: &RuleSet) -> Vec<String> {
    problems(set)
        .into_iter()
        .map(|p| match set.rules[p.index].name.trim() {
            "" => format!("Rule {}: {}", p.index + 1, p.problem),
            name => format!("Rule {} ({name}): {}", p.index + 1, p.problem),
        })
        .collect()
}

/// What's wrong with one rule by itself.
pub(crate) fn rule_problems(rule: &Rule) -> Vec<Problem> {
    let moves: Vec<&str> = rule
        .actions
        .iter()
        .filter_map(|a| match a {
            Action::Move { mailbox } => Some(mailbox.as_str()),
            _ => None,
        })
        .collect();
    let text_missing = rule.conditions.iter().any(|c| match c {
        Condition::From { text, .. }
        | Condition::To { text }
        | Condition::Subject { text }
        | Condition::ListId { text } => text.value().trim().is_empty(),
        Condition::SenderInContacts => false,
    });
    [
        (rule.id.trim().is_empty(), Problem::NoId),
        (rule.conditions.is_empty(), Problem::NoConditions),
        (rule.actions.is_empty(), Problem::NoActions),
        (text_missing, Problem::NoText),
        (
            !moves.is_empty() && rule.scope == Scope::AllAccounts,
            Problem::MoveInEveryAccount,
        ),
        (moves.iter().any(|m| m.trim().is_empty()), Problem::NoFolder),
        (moves.len() > 1, Problem::SeveralMoves),
    ]
    .into_iter()
    .filter_map(|(found, problem)| found.then_some(problem))
    .collect()
}

#[cfg(test)]
#[path = "format_tests.rs"]
mod tests;
