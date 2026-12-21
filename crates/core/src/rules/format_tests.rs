use super::*;

fn sample_rule(id: &str) -> Rule {
    Rule {
        id: id.into(),
        name: "Bank".into(),
        scope: Scope::Account {
            username: "me@example.com".into(),
            account_id: "u1".into(),
        },
        when: When::All,
        conditions: vec![Condition::From {
            text: Text::Is("billing@bank.example".into()),
            check: SenderCheck::DmarcPass,
        }],
        actions: vec![
            Action::Move {
                mailbox: "m-bank".into(),
            },
            Action::Stop,
        ],
    }
}

fn sample_set() -> RuleSet {
    RuleSet {
        format: FORMAT,
        rules: vec![
            sample_rule("r1"),
            Rule {
                id: "r2".into(),
                name: "Lists".into(),
                scope: Scope::AllAccounts,
                when: When::Any,
                conditions: vec![
                    Condition::ListId {
                        text: Text::Contains("rust-lang".into()),
                    },
                    Condition::To {
                        text: Text::Is("lists@example.com".into()),
                    },
                    Condition::Subject {
                        text: Text::Contains("[announce]".into()),
                    },
                    Condition::SenderInContacts,
                ],
                actions: vec![Action::MarkRead, Action::Star],
            },
        ],
    }
}

fn problems_of(rule: Rule) -> Vec<Problem> {
    rule_problems(&rule)
}

#[test]
fn a_set_comes_back_as_it_was_saved() {
    let set = sample_set();
    let json = encode(&set).expect("no problems");
    assert!(json.ends_with('\n'));
    assert_eq!(decode(json.as_bytes()), Loaded::Rules(set));
}

#[test]
fn the_stored_format_is_fixed() {
    // What every client reads and writes: a change here is a new format.
    let json = r#"{
      "format": 1,
      "rules": [{
        "id": "r1",
        "name": "Bank",
        "scope": { "kind": "account", "username": "me@example.com", "account_id": "u1" },
        "when": "all",
        "conditions": [
          { "field": "from", "text": { "test": "is", "value": "billing@bank.example" },
            "check": "dmarc_pass" }
        ],
        "actions": [ { "action": "move", "mailbox": "m-bank" }, { "action": "stop" } ]
      }, {
        "id": "r2",
        "name": "Lists",
        "scope": { "kind": "all_accounts" },
        "when": "any",
        "conditions": [
          { "field": "list_id", "text": { "test": "contains", "value": "rust-lang" } },
          { "field": "to", "text": { "test": "is", "value": "lists@example.com" } },
          { "field": "subject", "text": { "test": "contains", "value": "[announce]" } },
          { "field": "sender_in_contacts" }
        ],
        "actions": [ { "action": "mark_read" }, { "action": "star" } ]
      }]
    }"#;
    assert_eq!(decode(json.as_bytes()), Loaded::Rules(sample_set()));
}

#[test]
fn a_newer_format_is_left_alone() {
    let json = r#"{ "format": 2, "rules": [{ "something": "new" }] }"#;
    assert_eq!(decode(json.as_bytes()), Loaded::Newer { format: 2 });
}

#[test]
fn what_this_client_cant_read_is_unreadable() {
    for json in [
        "",
        "not json",
        r#"{ "rules": [] }"#,
        r#"{ "format": 0, "rules": [] }"#,
        r#"{ "format": 1 }"#,
        r#"{ "format": 1, "rules": [], "extra": true }"#,
        r#"{ "format": 1, "rules": [{ "id": "r", "name": "", "scope": { "kind": "all_accounts" },
             "when": "all", "conditions": [{ "field": "header", "name": "X" }], "actions": [] }] }"#,
        r#"{ "format": 1, "rules": [{ "id": "r", "name": "", "scope": { "kind": "all_accounts" },
             "when": "all", "conditions": [{ "field": "sender_in_contacts", "not": true }],
             "actions": [] }] }"#,
        r#"{ "format": 1, "rules": [{ "id": "r", "name": "", "scope": { "kind": "all_accounts" },
             "when": "all", "conditions": [{ "field": "sender_in_contacts" }],
             "actions": [{ "action": "star", "colour": "red" }] }] }"#,
        r#"{ "format": 1, "rules": [{ "id": "r", "name": "", "scope": { "kind": "all_accounts",
             "except": "u2" }, "when": "all", "conditions": [{ "field": "sender_in_contacts" }],
             "actions": [{ "action": "star" }] }] }"#,
    ] {
        assert!(
            matches!(decode(json.as_bytes()), Loaded::Unreadable(_)),
            "{json:?} should be unreadable"
        );
    }
}

#[test]
fn a_sound_rule_has_no_problems() {
    assert_eq!(problems(&sample_set()), vec![]);
}

#[test]
fn each_missing_part_is_a_problem() {
    let mut rule = sample_rule(" ");
    rule.conditions.clear();
    rule.actions.clear();
    assert_eq!(
        problems_of(rule),
        vec![Problem::NoId, Problem::NoConditions, Problem::NoActions]
    );

    let mut rule = sample_rule("r");
    rule.conditions.push(Condition::Subject {
        text: Text::Contains("  ".into()),
    });
    assert_eq!(problems_of(rule), vec![Problem::NoText]);
}

#[test]
fn a_move_needs_one_account_one_folder() {
    let mut rule = sample_rule("r");
    rule.scope = Scope::AllAccounts;
    assert_eq!(problems_of(rule), vec![Problem::MoveInEveryAccount]);

    let mut rule = sample_rule("r");
    rule.actions = vec![Action::Move { mailbox: "".into() }];
    assert_eq!(problems_of(rule), vec![Problem::NoFolder]);

    let mut rule = sample_rule("r");
    rule.actions.push(Action::Move {
        mailbox: "m-other".into(),
    });
    assert_eq!(problems_of(rule), vec![Problem::SeveralMoves]);
}

#[test]
fn a_repeated_id_is_the_later_rules_problem() {
    let set = RuleSet {
        format: FORMAT,
        rules: vec![sample_rule("r1"), sample_rule("r2"), sample_rule("r1")],
    };
    assert_eq!(
        problems(&set),
        vec![RuleProblem {
            index: 2,
            problem: Problem::SameId
        }]
    );
}

#[test]
fn a_set_with_problems_isnt_saved() {
    let mut set = sample_set();
    set.rules[1].actions.clear();
    assert_eq!(
        encode(&set),
        Err(vec![RuleProblem {
            index: 1,
            problem: Problem::NoActions
        }])
    );
}

#[test]
fn new_rule_ids_differ() {
    assert_ne!(new_rule_id(), new_rule_id());
    assert!(!new_rule_id().is_empty());
}

#[test]
fn problem_lines_name_each_rule() {
    let mut set = RuleSet::default();
    set.rules.push(Rule {
        id: "r1".into(),
        name: " Bank ".into(),
        scope: Scope::AllAccounts,
        when: When::All,
        conditions: Vec::new(),
        actions: vec![Action::Star],
    });
    set.rules.push(Rule {
        id: "r2".into(),
        name: String::new(),
        scope: Scope::AllAccounts,
        when: When::Any,
        conditions: vec![Condition::SenderInContacts],
        actions: Vec::new(),
    });
    assert_eq!(
        problem_lines(&set),
        [
            "Rule 1 (Bank): the rule has no conditions",
            "Rule 2: the rule has no actions",
        ]
    );
}
