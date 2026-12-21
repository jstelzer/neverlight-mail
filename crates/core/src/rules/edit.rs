//! Editing a set as the clients' editors do (#339): each change a form can
//! make, with the labels every client shows, so they all edit alike.
//! Problems are left to `problems`: an edit never refuses.

use super::format::{
    Action, Condition, Rule, RuleSet, Scope, SenderCheck, Text, When, new_rule_id,
};

/// What a condition looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    From,
    To,
    Subject,
    ListId,
    SenderInContacts,
}

impl Field {
    pub const ALL: [Field; 5] = [
        Field::From,
        Field::To,
        Field::Subject,
        Field::ListId,
        Field::SenderInContacts,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Field::From => "From",
            Field::To => "To or Cc",
            Field::Subject => "Subject",
            Field::ListId => "List-Id",
            Field::SenderInContacts => "Sender is in contacts",
        }
    }

    pub fn of(condition: &Condition) -> Field {
        match condition {
            Condition::From { .. } => Field::From,
            Condition::To { .. } => Field::To,
            Condition::Subject { .. } => Field::Subject,
            Condition::ListId { .. } => Field::ListId,
            Condition::SenderInContacts => Field::SenderInContacts,
        }
    }
}

/// How a condition's text is matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Test {
    Contains,
    Is,
}

impl Test {
    pub const ALL: [Test; 2] = [Test::Contains, Test::Is];

    pub fn label(self) -> &'static str {
        match self {
            Test::Contains => "contains",
            Test::Is => "is",
        }
    }

    pub fn of(text: &Text) -> Test {
        match text {
            Text::Contains(_) => Test::Contains,
            Text::Is(_) => Test::Is,
        }
    }
}

/// What an action does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Move,
    MarkRead,
    Star,
    Stop,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Move, Kind::MarkRead, Kind::Star, Kind::Stop];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Move => "Move to",
            Kind::MarkRead => "Mark read",
            Kind::Star => "Star",
            Kind::Stop => "Stop (no later rule)",
        }
    }

    pub fn of(action: &Action) -> Kind {
        match action {
            Action::Move { .. } => Kind::Move,
            Action::MarkRead => Kind::MarkRead,
            Action::Star => Kind::Star,
            Action::Stop => Kind::Stop,
        }
    }
}

pub const WHEN_LABELS: [(When, &str); 2] = [
    (When::All, "All conditions hold"),
    (When::Any, "Any condition holds"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shift {
    Up,
    Down,
}

/// One change to a set: rules and their parts by place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    AddRule,
    RemoveRule(usize),
    MoveRule(usize, Shift),
    Name(usize, String),
    /// A move's folder belongs to one account, so changing the account
    /// clears it.
    Scope(usize, Scope),
    When(usize, When),
    AddCondition(usize),
    RemoveCondition(usize, usize),
    /// Keeps the text.
    Field(usize, usize, Field),
    Test(usize, usize, Test),
    Value(usize, usize, String),
    /// A From condition's DMARC check.
    Verified(usize, usize, bool),
    AddAction(usize),
    RemoveAction(usize, usize),
    Kind(usize, usize, Kind),
    /// A move's mailbox ID.
    Folder(usize, usize, String),
}

/// Make `edit` in `set`. A place out of range changes nothing.
pub fn edit(set: &mut RuleSet, edit: Edit) {
    match edit {
        Edit::AddRule => {
            let number = set.rules.len() + 1;
            set.rules.push(new_rule(number));
        }
        Edit::RemoveRule(r) => {
            if r < set.rules.len() {
                set.rules.remove(r);
            }
        }
        Edit::MoveRule(r, shift) => {
            let to = match shift {
                Shift::Up => r.checked_sub(1),
                Shift::Down => Some(r + 1),
            };
            if let Some(to) = to.filter(|to| *to < set.rules.len() && r < set.rules.len()) {
                set.rules.swap(r, to);
            }
        }
        edit => {
            let Some(rule) = rule_at(set, &edit) else {
                return;
            };
            edit_rule(rule, edit);
        }
    }
}

/// A new rule as an editor adds it: every account, From contains nothing
/// yet, mark read.
pub fn new_rule(number: usize) -> Rule {
    Rule {
        id: new_rule_id(),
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

fn rule_at<'a>(set: &'a mut RuleSet, edit: &Edit) -> Option<&'a mut Rule> {
    let r = match edit {
        Edit::Name(r, _)
        | Edit::Scope(r, _)
        | Edit::When(r, _)
        | Edit::AddCondition(r)
        | Edit::RemoveCondition(r, _)
        | Edit::Field(r, ..)
        | Edit::Test(r, ..)
        | Edit::Value(r, ..)
        | Edit::Verified(r, ..)
        | Edit::AddAction(r)
        | Edit::RemoveAction(r, _)
        | Edit::Kind(r, ..)
        | Edit::Folder(r, ..) => *r,
        Edit::AddRule | Edit::RemoveRule(_) | Edit::MoveRule(..) => return None,
    };
    set.rules.get_mut(r)
}

/// An edit within one rule.
fn edit_rule(rule: &mut Rule, edit: Edit) {
    match edit {
        Edit::Name(_, name) => rule.name = name,
        Edit::Scope(_, scope) => {
            if scope != rule.scope {
                for action in &mut rule.actions {
                    if let Action::Move { mailbox } = action {
                        mailbox.clear();
                    }
                }
                rule.scope = scope;
            }
        }
        Edit::When(_, when) => rule.when = when,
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
                *text = match test {
                    Test::Is => Text::Is(value),
                    Test::Contains => Text::Contains(value),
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
            if let Some(action) = rule.actions.get_mut(a)
                && Kind::of(action) != kind
            {
                *action = match kind {
                    Kind::Move => Action::Move {
                        mailbox: String::new(),
                    },
                    Kind::MarkRead => Action::MarkRead,
                    Kind::Star => Action::Star,
                    Kind::Stop => Action::Stop,
                };
            }
        }
        Edit::Folder(_, a, id) => {
            if let Some(Action::Move { mailbox }) = rule.actions.get_mut(a) {
                *mailbox = id;
            }
        }
        _ => {}
    }
}

/// A condition's text: none for `SenderInContacts`.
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
fn with_field(condition: &Condition, field: Field) -> Condition {
    if Field::of(condition) == field {
        return condition.clone();
    }
    let text = text_of(condition)
        .cloned()
        .unwrap_or_else(|| Text::Contains(String::new()));
    match field {
        Field::From => Condition::From {
            text,
            check: SenderCheck::None,
        },
        Field::To => Condition::To { text },
        Field::Subject => Condition::Subject { text },
        Field::ListId => Condition::ListId { text },
        Field::SenderInContacts => Condition::SenderInContacts,
    }
}

#[cfg(test)]
#[path = "edit_tests.rs"]
mod tests;
