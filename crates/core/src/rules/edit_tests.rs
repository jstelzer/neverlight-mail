use super::*;
use crate::engine::rules::format::problem_lines;

fn bank() -> RuleSet {
    RuleSet {
        rules: vec![Rule {
            id: "r1".into(),
            name: "Bank".into(),
            scope: Scope::AllAccounts,
            when: When::All,
            conditions: vec![Condition::From {
                text: Text::Contains("bank.example".into()),
                check: SenderCheck::None,
            }],
            actions: vec![Action::Star],
        }],
        ..RuleSet::default()
    }
}

fn me() -> Scope {
    Scope::Account {
        username: "me@example.com".into(),
        account_id: "u1".into(),
    }
}

#[test]
fn a_new_rule_gets_an_id_and_its_problems_until_filled_in() {
    let mut set = bank();
    edit(&mut set, Edit::AddRule);
    edit(&mut set, Edit::Kind(1, 0, Kind::Move));
    let rule = &set.rules[1];
    assert!(!rule.id.is_empty() && rule.id != "r1");
    assert_eq!(rule.name, "Rule 2");
    assert_eq!(
        problem_lines(&set),
        [
            "Rule 2 (Rule 2): a condition has no text to look for",
            "Rule 2 (Rule 2): a move needs the rule to be for one account",
            "Rule 2 (Rule 2): a move names no folder",
        ]
    );
    edit(&mut set, Edit::Value(1, 0, "news@example.org".into()));
    edit(&mut set, Edit::Scope(1, me()));
    edit(&mut set, Edit::Folder(1, 0, "mb-lists".into()));
    assert_eq!(problem_lines(&set), Vec::<String>::new());

    // Another account's folder doesn't follow the rule there.
    edit(&mut set, Edit::Scope(1, Scope::AllAccounts));
    assert_eq!(
        set.rules[1].actions,
        [Action::Move {
            mailbox: String::new()
        }]
    );
}

#[test]
fn the_same_account_keeps_the_folder_and_the_same_kind_its_move() {
    let mut set = bank();
    edit(&mut set, Edit::Scope(0, me()));
    edit(&mut set, Edit::Kind(0, 0, Kind::Move));
    edit(&mut set, Edit::Folder(0, 0, "mb-bank".into()));
    edit(&mut set, Edit::Scope(0, me()));
    edit(&mut set, Edit::Kind(0, 0, Kind::Move));
    assert_eq!(
        set.rules[0].actions,
        [Action::Move {
            mailbox: "mb-bank".into()
        }]
    );
}

#[test]
fn conditions_keep_their_text_across_fields_and_tests() {
    let mut set = bank();
    edit(&mut set, Edit::Test(0, 0, Test::Is));
    edit(&mut set, Edit::Verified(0, 0, true));
    assert_eq!(
        set.rules[0].conditions[0],
        Condition::From {
            text: Text::Is("bank.example".into()),
            check: SenderCheck::DmarcPass,
        }
    );
    edit(&mut set, Edit::Field(0, 0, Field::From));
    assert_eq!(Field::of(&set.rules[0].conditions[0]), Field::From);
    assert_eq!(
        set.rules[0].conditions[0],
        Condition::From {
            text: Text::Is("bank.example".into()),
            check: SenderCheck::DmarcPass,
        },
        "the same field changes nothing"
    );
    edit(&mut set, Edit::Field(0, 0, Field::Subject));
    assert_eq!(
        set.rules[0].conditions[0],
        Condition::Subject {
            text: Text::Is("bank.example".into())
        }
    );
    edit(&mut set, Edit::Field(0, 0, Field::SenderInContacts));
    edit(&mut set, Edit::Verified(0, 0, true));
    edit(&mut set, Edit::Value(0, 0, "ignored".into()));
    assert_eq!(set.rules[0].conditions[0], Condition::SenderInContacts);
    edit(&mut set, Edit::RemoveCondition(0, 5));
    edit(&mut set, Edit::RemoveCondition(0, 0));
    assert!(set.rules[0].conditions.is_empty());
}

#[test]
fn rules_move_and_go() {
    let mut set = bank();
    edit(&mut set, Edit::AddRule);
    let second = set.rules[1].id.clone();
    edit(&mut set, Edit::MoveRule(0, Shift::Up));
    edit(&mut set, Edit::MoveRule(1, Shift::Down));
    edit(&mut set, Edit::MoveRule(7, Shift::Up));
    assert_eq!(set.rules[1].id, second, "nothing past the ends");
    edit(&mut set, Edit::MoveRule(1, Shift::Up));
    assert_eq!(set.rules[0].id, second);
    edit(&mut set, Edit::RemoveRule(0));
    edit(&mut set, Edit::RemoveRule(3));
    assert_eq!(set.rules.len(), 1);
    assert_eq!(set.rules[0].id, "r1");
    edit(&mut set, Edit::Name(4, "nobody".into()));
    assert_eq!(set, bank(), "a rule out of range changes nothing");
}
