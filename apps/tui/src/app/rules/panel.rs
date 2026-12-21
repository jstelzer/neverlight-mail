//! `S`'s panel: a copy of the rules (`draft`) edited with core's edits
//! (`rules::edit`), the list of rules or one rule's rows. Keys are decided
//! here, without an `App` (`RulesPanel::key`); saving and the accounts are
//! `editing.rs`'s.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use neverlight_mail_core::account_identity::ServerIdentity;
use neverlight_mail_core::rules::{
    self, Action, Condition, Edit, Field, Kind, Rule, RuleSet, Scope, SenderCheck, Shift, Test,
    WHEN_LABELS,
};

/// An account rules can name: one connected here.
#[derive(Debug, Clone)]
pub struct Choice {
    pub account_id: String,
    pub label: String,
    pub identity: ServerIdentity,
    /// The folders a move can go to (not the Inbox): mailbox ID and path.
    pub folders: Vec<(String, String)>,
}

impl Choice {
    pub fn scope(&self) -> Scope {
        Scope::Account {
            username: self.identity.username.clone(),
            account_id: self.identity.account_id.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelStep {
    /// The accounts' folders are being read.
    Loading,
    Editing,
    Saving,
}

/// Where the cursor is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    List(usize),
    Rule { rule: usize, row: usize },
}

/// One rule's rows, top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Name,
    Scope,
    When,
    Condition(usize),
    AddCondition,
    Action(usize),
    AddAction,
}

pub fn rows(rule: &Rule) -> Vec<Row> {
    let mut rows = vec![Row::Name, Row::Scope, Row::When];
    rows.extend((0..rule.conditions.len()).map(Row::Condition));
    rows.push(Row::AddCondition);
    rows.extend((0..rule.actions.len()).map(Row::Action));
    rows.push(Row::AddAction);
    rows
}

/// A key that needs pressing again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Nothing,
    /// `x` on a rule in the list.
    Delete(usize),
    /// Esc with changes not saved.
    Discard,
}

/// What a key asks of the app.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    Close,
    Save,
}

/// Whether the rules found can be changed here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Editable {
    Yes,
    /// Several homes, or a newer app's rules: the panel only shows why.
    No,
}

pub struct RulesPanel {
    pub draft: RuleSet,
    /// What the draft started from.
    pub base: RuleSet,
    pub choices: Vec<Choice>,
    /// Where a first save keeps them (an index into `choices`).
    pub new_home: usize,
    pub place: Place,
    /// Text being typed for the row under the cursor.
    pub typing: Option<String>,
    pub step: PanelStep,
    pub ask: Ask,
    pub error: Option<String>,
}

#[derive(Clone, Copy)]
enum Dir {
    Back,
    On,
}

/// `i` moved one step in `len` places, round.
fn cycle(i: usize, len: usize, dir: Dir) -> usize {
    match dir {
        _ if len == 0 => 0,
        Dir::On => (i + 1) % len,
        Dir::Back => (i + len - 1) % len,
    }
}

impl RulesPanel {
    pub fn new(base: RuleSet) -> Self {
        Self {
            draft: base.clone(),
            base,
            choices: Vec::new(),
            new_home: 0,
            place: Place::List(0),
            typing: None,
            step: PanelStep::Loading,
            ask: Ask::Nothing,
            error: None,
        }
    }

    pub fn edited(&self) -> bool {
        self.draft != self.base
    }

    /// The account a rule for `scope` moves within.
    pub fn choice_for(&self, scope: &Scope) -> Option<&Choice> {
        self.choices.iter().find(|c| c.scope() == *scope)
    }

    /// A rule's account as listed: "Every account", a connected one's label,
    /// or the username of one not connected here.
    pub fn scope_label(&self, scope: &Scope) -> String {
        match scope {
            Scope::AllAccounts => "Every account".into(),
            Scope::Account { username, .. } => self.choice_for(scope).map_or_else(
                || format!("{username} (not connected here)"),
                |c| c.label.clone(),
            ),
        }
    }

    fn edit(&mut self, edit: Edit) {
        rules::edit(&mut self.draft, edit);
        self.keep_place();
    }

    /// After an edit or a new set: the cursor on a row that's there.
    pub fn keep_place(&mut self) {
        let count = self.draft.rules.len();
        self.place = match self.place {
            Place::List(at) => Place::List(at.min(count.saturating_sub(1))),
            Place::Rule { rule, row } => match self.draft.rules.get(rule) {
                Some(r) => Place::Rule {
                    rule,
                    row: row.min(rows(r).len() - 1),
                },
                None => Place::List(count.saturating_sub(1)),
            },
        };
    }

    /// A key while the panel is open.
    pub fn key(&mut self, key: KeyEvent, editable: Editable) -> Outcome {
        if key.code == KeyCode::Esc && self.step == PanelStep::Loading {
            return Outcome::Close;
        }
        if self.step != PanelStep::Editing || editable == Editable::No {
            return match key.code {
                KeyCode::Esc | KeyCode::Char('q') => Outcome::Close,
                _ => Outcome::Nothing,
            };
        }
        if self.typing.is_some() {
            self.type_key(key.code);
            return Outcome::Nothing;
        }
        let ask = std::mem::replace(&mut self.ask, Ask::Nothing);
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return match key.code {
                KeyCode::Char('s') => Outcome::Save,
                _ => Outcome::Nothing,
            };
        }
        match key.code {
            KeyCode::Char('u') => {
                self.draft = self.base.clone();
                self.keep_place();
                return Outcome::Nothing;
            }
            KeyCode::Char('a') => {
                self.new_home = cycle(self.new_home, self.choices.len(), Dir::On);
                return Outcome::Nothing;
            }
            _ => {}
        }
        match self.place {
            Place::List(at) => self.list_key(key.code, at, ask),
            Place::Rule { rule, row } => {
                self.rule_key(key.code, rule, row);
                Outcome::Nothing
            }
        }
    }

    fn list_key(&mut self, code: KeyCode, at: usize, ask: Ask) -> Outcome {
        let count = self.draft.rules.len();
        match code {
            KeyCode::Esc | KeyCode::Char('q') => {
                if self.edited() && ask != Ask::Discard {
                    self.ask = Ask::Discard;
                } else {
                    return Outcome::Close;
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.place = Place::List((at + 1).min(count.saturating_sub(1)));
            }
            KeyCode::Up | KeyCode::Char('k') => self.place = Place::List(at.saturating_sub(1)),
            KeyCode::Char('J') => {
                self.edit(Edit::MoveRule(at, Shift::Down));
                self.place = Place::List((at + 1).min(count.saturating_sub(1)));
            }
            KeyCode::Char('K') => {
                self.edit(Edit::MoveRule(at, Shift::Up));
                self.place = Place::List(at.saturating_sub(1));
            }
            KeyCode::Char('n') => {
                self.edit(Edit::AddRule);
                self.place = Place::Rule {
                    rule: count,
                    row: 0,
                };
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') if at < count => {
                self.place = Place::Rule { rule: at, row: 0 };
            }
            KeyCode::Char('x') if at < count => {
                if ask == Ask::Delete(at) {
                    self.edit(Edit::RemoveRule(at));
                } else {
                    self.ask = Ask::Delete(at);
                }
            }
            _ => {}
        }
        Outcome::Nothing
    }

    fn rule_key(&mut self, code: KeyCode, r: usize, row: usize) {
        let Some(rule) = self.draft.rules.get(r) else {
            return;
        };
        let rows = rows(rule);
        let Some(&here) = rows.get(row) else {
            return;
        };
        match code {
            KeyCode::Esc | KeyCode::Char('q') => self.place = Place::List(r),
            KeyCode::Down | KeyCode::Char('j') => {
                self.place = Place::Rule {
                    rule: r,
                    row: (row + 1).min(rows.len() - 1),
                };
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.place = Place::Rule {
                    rule: r,
                    row: row.saturating_sub(1),
                };
            }
            KeyCode::Enter => self.enter(r, here),
            KeyCode::Right | KeyCode::Char('l') => self.change(r, here, Dir::On),
            KeyCode::Left | KeyCode::Char('h') => self.change(r, here, Dir::Back),
            KeyCode::Char('f') => self.folder(r, here, Dir::On),
            KeyCode::Char('F') => self.folder(r, here, Dir::Back),
            KeyCode::Char('t') => {
                if let Row::Condition(c) = here
                    && let Some(text) = rule.conditions.get(c).and_then(rules::text_of)
                {
                    let test = match Test::of(text) {
                        Test::Contains => Test::Is,
                        Test::Is => Test::Contains,
                    };
                    self.edit(Edit::Test(r, c, test));
                }
            }
            KeyCode::Char('v') => {
                if let Row::Condition(c) = here
                    && let Some(Condition::From { check, .. }) = rule.conditions.get(c)
                {
                    let on = *check == SenderCheck::None;
                    self.edit(Edit::Verified(r, c, on));
                }
            }
            KeyCode::Char('x') => match here {
                Row::Condition(c) => self.edit(Edit::RemoveCondition(r, c)),
                Row::Action(a) => self.edit(Edit::RemoveAction(r, a)),
                _ => {}
            },
            _ => {}
        }
    }

    /// Enter: type a name or a condition's text, add a row, or step a choice.
    fn enter(&mut self, r: usize, here: Row) {
        let rule = &self.draft.rules[r];
        match here {
            Row::Name => self.typing = Some(rule.name.clone()),
            Row::Condition(c) => match rule.conditions.get(c).and_then(rules::text_of) {
                Some(text) => self.typing = Some(text.value().to_owned()),
                None => self.change(r, here, Dir::On),
            },
            Row::AddCondition => self.edit(Edit::AddCondition(r)),
            Row::AddAction => self.edit(Edit::AddAction(r)),
            Row::Scope | Row::When | Row::Action(_) => self.change(r, here, Dir::On),
        }
    }

    /// ← →: the row's choice, one step.
    fn change(&mut self, r: usize, here: Row, dir: Dir) {
        let rule = &self.draft.rules[r];
        let edit = match here {
            Row::Scope => {
                let places = self.choices.len() + 1;
                let at = match &rule.scope {
                    Scope::AllAccounts => 0,
                    scope => self
                        .choices
                        .iter()
                        .position(|c| c.scope() == *scope)
                        .map_or(0, |i| i + 1),
                };
                let scope = match cycle(at, places, dir) {
                    0 => Scope::AllAccounts,
                    i => self.choices[i - 1].scope(),
                };
                Edit::Scope(r, scope)
            }
            Row::When => {
                let at = WHEN_LABELS
                    .iter()
                    .position(|(w, _)| *w == rule.when)
                    .unwrap_or(0);
                Edit::When(r, WHEN_LABELS[cycle(at, WHEN_LABELS.len(), dir)].0)
            }
            Row::Condition(c) => {
                let Some(condition) = rule.conditions.get(c) else {
                    return;
                };
                let at = Field::ALL
                    .iter()
                    .position(|f| *f == Field::of(condition))
                    .unwrap_or(0);
                Edit::Field(r, c, Field::ALL[cycle(at, Field::ALL.len(), dir)])
            }
            Row::Action(a) => {
                let Some(action) = rule.actions.get(a) else {
                    return;
                };
                let at = Kind::ALL
                    .iter()
                    .position(|k| *k == Kind::of(action))
                    .unwrap_or(0);
                Edit::Kind(r, a, Kind::ALL[cycle(at, Kind::ALL.len(), dir)])
            }
            Row::Name | Row::AddCondition | Row::AddAction => return,
        };
        self.edit(edit);
    }

    /// `f` / `F`: a move's folder, one step through its account's.
    fn folder(&mut self, r: usize, here: Row, dir: Dir) {
        let Row::Action(a) = here else {
            return;
        };
        let rule = &self.draft.rules[r];
        let Some(Action::Move { mailbox }) = rule.actions.get(a) else {
            return;
        };
        let Some(choice) = self.choice_for(&rule.scope) else {
            self.error =
                Some("A move needs the rule to be for one account: ← → on its account".into());
            return;
        };
        let folders = &choice.folders;
        if folders.is_empty() {
            return;
        }
        let next = match folders.iter().position(|(id, _)| id == mailbox) {
            Some(at) => cycle(at, folders.len(), dir),
            None => 0,
        };
        let id = folders[next].0.clone();
        self.edit(Edit::Folder(r, a, id));
    }

    fn type_key(&mut self, code: KeyCode) {
        let Some(text) = self.typing.as_mut() else {
            return;
        };
        match code {
            KeyCode::Char(c) => text.push(c),
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Esc => self.typing = None,
            KeyCode::Enter => {
                let text = self.typing.take().unwrap_or_default();
                let Place::Rule { rule, row } = self.place else {
                    return;
                };
                let Some(here) = self
                    .draft
                    .rules
                    .get(rule)
                    .and_then(|r| rows(r).get(row).copied())
                else {
                    return;
                };
                match here {
                    Row::Name => self.edit(Edit::Name(rule, text)),
                    Row::Condition(c) => self.edit(Edit::Value(rule, c, text)),
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "panel_tests.rs"]
mod tests;
