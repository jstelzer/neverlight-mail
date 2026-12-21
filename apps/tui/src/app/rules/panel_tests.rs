use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use neverlight_mail_core::account_identity::ServerIdentity;
use neverlight_mail_core::rules::{
    Action, Condition, RuleSet, Scope, SenderCheck, Text, problem_lines,
};

use super::*;

fn press(panel: &mut RulesPanel, codes: &[KeyCode]) -> Outcome {
    let mut last = Outcome::Nothing;
    for code in codes {
        last = panel.key(KeyEvent::new(*code, KeyModifiers::NONE), Editable::Yes);
    }
    last
}

fn typed(panel: &mut RulesPanel, text: &str) {
    for c in text.chars() {
        press(panel, &[KeyCode::Char(c)]);
    }
}

fn editing() -> RulesPanel {
    let mut panel = RulesPanel::new(RuleSet::default());
    panel.choices = vec![Choice {
        account_id: "a".into(),
        label: "Home".into(),
        identity: ServerIdentity {
            username: "me@example.com".into(),
            account_id: "u1".into(),
        },
        folders: vec![
            ("mb-lists".into(), "Lists".into()),
            ("mb-bank".into(), "Bank".into()),
        ],
    }];
    panel.step = PanelStep::Editing;
    panel
}

#[test]
fn a_rule_is_made_from_the_keys_alone() {
    let mut panel = editing();
    press(&mut panel, &[KeyCode::Char('n')]);
    assert_eq!(panel.place, Place::Rule { rule: 0, row: 0 });
    // Name: Enter, type over it, Enter.
    press(&mut panel, &[KeyCode::Enter]);
    for _ in 0.."Rule 1".len() {
        press(&mut panel, &[KeyCode::Backspace]);
    }
    typed(&mut panel, "Lists");
    press(&mut panel, &[KeyCode::Enter]);
    // For: the account.
    press(&mut panel, &[KeyCode::Char('j'), KeyCode::Right]);
    // The condition: List-Id contains "example.org".
    press(&mut panel, &[KeyCode::Char('j'), KeyCode::Char('j')]);
    press(
        &mut panel,
        &[KeyCode::Right, KeyCode::Right, KeyCode::Right],
    );
    press(&mut panel, &[KeyCode::Enter]);
    typed(&mut panel, "example.org");
    press(&mut panel, &[KeyCode::Enter]);
    // The action: Mark read, one back is Move; the first folder, then the next.
    press(
        &mut panel,
        &[KeyCode::Char('j'), KeyCode::Char('j'), KeyCode::Left],
    );
    press(&mut panel, &[KeyCode::Char('f'), KeyCode::Char('f')]);

    let rule = &panel.draft.rules[0];
    assert_eq!(rule.name, "Lists");
    assert_eq!(
        rule.scope,
        Scope::Account {
            username: "me@example.com".into(),
            account_id: "u1".into()
        }
    );
    assert_eq!(
        rule.conditions,
        [Condition::ListId {
            text: Text::Contains("example.org".into())
        }]
    );
    assert_eq!(
        rule.actions,
        [Action::Move {
            mailbox: "mb-bank".into()
        }]
    );
    assert_eq!(problem_lines(&panel.draft), Vec::<String>::new());
    assert_eq!(press(&mut panel, &[KeyCode::Esc]), Outcome::Nothing);
    assert_eq!(panel.place, Place::List(0));
    let save = panel.key(
        KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
        Editable::Yes,
    );
    assert_eq!(save, Outcome::Save);
}

#[test]
fn a_from_condition_is_checked_and_typing_esc_keeps_the_text() {
    let mut panel = editing();
    press(&mut panel, &[KeyCode::Char('n')]);
    for _ in 0..3 {
        press(&mut panel, &[KeyCode::Char('j')]);
    }
    press(&mut panel, &[KeyCode::Char('t'), KeyCode::Char('v')]);
    press(&mut panel, &[KeyCode::Enter]);
    typed(&mut panel, "x");
    press(&mut panel, &[KeyCode::Esc]);
    assert_eq!(
        panel.draft.rules[0].conditions[0],
        Condition::From {
            text: Text::Is(String::new()),
            check: SenderCheck::DmarcPass,
        }
    );
    // A move with every account: no folder to pick, and it says why.
    press(
        &mut panel,
        &[KeyCode::Char('j'), KeyCode::Char('j'), KeyCode::Left],
    );
    press(&mut panel, &[KeyCode::Char('f')]);
    assert!(panel.error.is_some());
    press(&mut panel, &[KeyCode::Char('x')]);
    assert!(panel.draft.rules[0].actions.is_empty());
}

#[test]
fn deleting_and_leaving_ask_twice() {
    let mut panel = editing();
    press(
        &mut panel,
        &[
            KeyCode::Char('n'),
            KeyCode::Esc,
            KeyCode::Char('n'),
            KeyCode::Esc,
        ],
    );
    assert_eq!(panel.draft.rules.len(), 2);
    assert_eq!(panel.place, Place::List(1));
    press(&mut panel, &[KeyCode::Char('K')]);
    assert_eq!(panel.draft.rules[0].name, "Rule 2");
    assert_eq!(panel.place, Place::List(0));

    press(&mut panel, &[KeyCode::Char('x')]);
    assert_eq!(panel.ask, Ask::Delete(0));
    press(&mut panel, &[KeyCode::Char('j'), KeyCode::Char('x')]);
    assert_eq!(panel.draft.rules.len(), 2, "another key cancels it");
    press(&mut panel, &[KeyCode::Char('x')]);
    assert_eq!(panel.draft.rules.len(), 1);
    assert_eq!(panel.place, Place::List(0));

    assert_eq!(press(&mut panel, &[KeyCode::Esc]), Outcome::Nothing);
    assert_eq!(panel.ask, Ask::Discard);
    assert_eq!(press(&mut panel, &[KeyCode::Esc]), Outcome::Close);

    let mut panel = editing();
    press(
        &mut panel,
        &[KeyCode::Char('n'), KeyCode::Esc, KeyCode::Char('u')],
    );
    assert!(!panel.edited(), "u undoes it all");
    assert_eq!(press(&mut panel, &[KeyCode::Esc]), Outcome::Close);
}

#[test]
fn rules_that_cant_be_changed_only_close() {
    let mut panel = editing();
    let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
    assert_eq!(
        panel.key(key(KeyCode::Char('n')), Editable::No),
        Outcome::Nothing
    );
    assert!(panel.draft.rules.is_empty());
    assert_eq!(panel.key(key(KeyCode::Esc), Editable::No), Outcome::Close);

    let mut loading = RulesPanel::new(RuleSet::default());
    assert_eq!(
        loading.key(key(KeyCode::Char('n')), Editable::Yes),
        Outcome::Nothing
    );
    assert_eq!(
        loading.key(key(KeyCode::Esc), Editable::Yes),
        Outcome::Close
    );
}
