//! Running the rules on one message (#339): no I/O, so every client sorts a
//! message the same way from the same facts. The caller fetches the facts
//! (`Incoming`) and carries out the `Outcome`.
//!
//! Rules run in order. Each matching rule's actions add up: the first move
//! wins (a later rule can still mark the message), and `Stop` ends the run
//! after its own rule. A rule with a problem (`format::problems`) never runs;
//! the rest still do.

use crate::engine::account_identity::ServerIdentity;
use crate::engine::trust::Dmarc;

use super::format::{Action, Condition, RuleSet, Scope, SenderCheck, Text, When, problems};

/// An address on a message, as the server parsed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub name: Option<String>,
    pub email: String,
}

/// Whether the message's one From address is in the account's contacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sender {
    Contact,
    NotContact,
}

/// What the rules look at in one new message.
#[derive(Debug, Clone, Copy)]
pub struct Incoming<'a> {
    pub account: &'a ServerIdentity,
    pub from: &'a [Address],
    /// To and Cc together.
    pub to: &'a [Address],
    pub subject: &'a str,
    /// The `List-Id` header, as it was sent.
    pub list_id: Option<&'a str>,
    pub sender: Sender,
    /// What the account's own mail server recorded (`trust::Dmarc::read`).
    pub dmarc: &'a Dmarc,
}

/// A keyword a rule sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Read,
    Starred,
}

/// What the rules do to one message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The mailbox (its ID) to move it to.
    pub move_to: Option<String>,
    /// Each once, in the order a rule first set it.
    pub marks: Vec<Mark>,
    /// The IDs of the rules that matched, in order.
    pub matched: Vec<String>,
}

/// Run `set` on `message`.
pub fn sort(set: &RuleSet, message: &Incoming<'_>) -> Outcome {
    let broken: Vec<usize> = problems(set).iter().map(|p| p.index).collect();
    let mut outcome = Outcome::default();
    for (index, rule) in set.rules.iter().enumerate() {
        if broken.contains(&index) || !in_scope(&rule.scope, message.account) {
            continue;
        }
        let mut holds = rule.conditions.iter().map(|c| holds(c, message));
        let matched = match rule.when {
            When::All => holds.all(|h| h),
            When::Any => holds.any(|h| h),
        };
        if !matched {
            continue;
        }
        outcome.matched.push(rule.id.clone());
        for action in &rule.actions {
            match action {
                Action::Move { mailbox } => {
                    outcome.move_to.get_or_insert_with(|| mailbox.clone());
                }
                Action::MarkRead => add_mark(&mut outcome.marks, Mark::Read),
                Action::Star => add_mark(&mut outcome.marks, Mark::Starred),
                Action::Stop => {}
            }
        }
        if rule.actions.contains(&Action::Stop) {
            break;
        }
    }
    outcome
}

fn add_mark(marks: &mut Vec<Mark>, mark: Mark) {
    if !marks.contains(&mark) {
        marks.push(mark);
    }
}

fn in_scope(scope: &Scope, account: &ServerIdentity) -> bool {
    match scope {
        Scope::AllAccounts => true,
        Scope::Account {
            username,
            account_id,
        } => *username == account.username && *account_id == account.account_id,
    }
}

fn holds(condition: &Condition, message: &Incoming<'_>) -> bool {
    match condition {
        Condition::From {
            text,
            check: SenderCheck::None,
        } => addresses_match(message.from, text),
        Condition::From {
            text,
            check: SenderCheck::DmarcPass,
        } => verified_from(message, text),
        Condition::To { text } => addresses_match(message.to, text),
        Condition::Subject { text } => text_matches(message.subject, text),
        Condition::ListId { text } => message
            .list_id
            .is_some_and(|raw| list_id_matches(raw, text)),
        Condition::SenderInContacts => message.sender == Sender::Contact,
    }
}

/// A From condition with the sender check: the message's one From address,
/// with a DMARC pass for its domain. The text is matched only against what
/// that pass vouches for, never a name or the rest of the address: `is` the
/// whole address, `contains` its domain, that domain or one under it.
fn verified_from(message: &Incoming<'_>, text: &Text) -> bool {
    let [one] = message.from else {
        return false;
    };
    let address = one.email.trim().to_lowercase();
    let Some((_, domain)) = address.rsplit_once('@') else {
        return false;
    };
    let wanted = text.value().trim().to_lowercase();
    let matched = match text {
        Text::Is(_) => address == wanted,
        Text::Contains(_) => {
            let wanted = wanted.trim_start_matches('@');
            domain == wanted || domain.ends_with(&format!(".{wanted}"))
        }
    };
    matched && message.dmarc.passes_for(&address)
}

/// `is`: an address, exactly; `contains`: in an address or a name.
fn addresses_match(addresses: &[Address], text: &Text) -> bool {
    addresses.iter().any(|a| match text {
        Text::Is(_) => text_matches(&a.email, text),
        Text::Contains(_) => {
            text_matches(&a.email, text) || a.name.as_deref().is_some_and(|n| text_matches(n, text))
        }
    })
}

/// `is`: the whole value, trimmed; `contains`: anywhere. Case aside.
fn text_matches(value: &str, text: &Text) -> bool {
    let value = value.trim().to_lowercase();
    let wanted = text.value().trim().to_lowercase();
    match text {
        Text::Is(_) => value == wanted,
        Text::Contains(_) => value.contains(&wanted),
    }
}

/// `is`: the id in a `List-Id` (`Name <id>`), or the whole value when it has
/// no angle brackets; `contains`: anywhere in it.
fn list_id_matches(raw: &str, text: &Text) -> bool {
    match text {
        Text::Is(_) => text_matches(list_id(raw), text),
        Text::Contains(_) => text_matches(raw, text),
    }
}

fn list_id(raw: &str) -> &str {
    let Some((_, rest)) = raw.rsplit_once('<') else {
        return raw;
    };
    rest.split_once('>').map_or(raw, |(id, _)| id)
}

#[cfg(test)]
#[path = "matching_tests.rs"]
mod tests;
