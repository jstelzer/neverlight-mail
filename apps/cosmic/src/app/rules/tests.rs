use cosmic::app::Core;
use neverlight_mail_core::config::{
    AccountCapabilities, AccountConfig, AuthMethod, HistorySync, LayoutConfig,
};
use neverlight_mail_core::rules::{Action, Condition, Rule, Scope, SenderCheck, Text, When};

use super::editor::{Choice, Edit, SaveState, Shift};
use super::*;
use crate::app::AccountState;

fn account(id: &str, state: ConnectionState) -> AccountState {
    let mut account = AccountState::new(AccountConfig {
        id: id.into(),
        label: format!("Account {id}"),
        jmap_url: String::new(),
        username: id.into(),
        auth: AuthMethod::AppPassword {
            token: String::new(),
        },
        email_addresses: Vec::new(),
        capabilities: AccountCapabilities::default(),
        history_sync: HistorySync::Off,
    });
    account.conn_state = state;
    account
}

fn model(accounts: Vec<AccountState>) -> AppModel {
    let mut app = AppModel::build(Core::default(), None, &LayoutConfig::default());
    app.accounts = accounts;
    app
}

fn set(rules: Vec<Rule>) -> RuleSet {
    RuleSet {
        rules,
        ..RuleSet::default()
    }
}

fn star_bank(id: &str) -> Rule {
    Rule {
        id: id.into(),
        name: "Bank".into(),
        scope: Scope::AllAccounts,
        when: When::All,
        conditions: vec![Condition::From {
            text: Text::Contains("bank.example".into()),
            check: SenderCheck::None,
        }],
        actions: vec![Action::Star],
    }
}

fn holding(rules: RuleSet) -> Found {
    Found::Rules {
        set: rules,
        version: Version::default(),
    }
}

fn now(app: &AppModel) -> RulesNow {
    app.rules.receiver().borrow().clone()
}

fn runs(app: &AppModel) -> Option<usize> {
    match now(app) {
        RulesNow::Settled(rules) => rules.map(|r| r.rules.len()),
        RulesNow::Unsettled => panic!("still unsettled"),
    }
}

#[test]
fn syncs_wait_for_every_connecting_account() {
    let mut app = model(vec![
        account("a", ConnectionState::Syncing),
        account("b", ConnectionState::Connecting),
        account("c", ConnectionState::Error("refused".into())),
        account("d", ConnectionState::Disconnected),
    ]);
    let _ = app.handle_rules(RulesMsg::Looked {
        account_id: "a".into(),
        result: Ok(Found::Nothing(Version::default())),
    });
    assert!(
        matches!(now(&app), RulesNow::Unsettled),
        "b is still connecting"
    );

    // The home connecting last: its rules run from the first sync.
    let _ = app.handle_rules(RulesMsg::Looked {
        account_id: "b".into(),
        result: Ok(holding(set(vec![star_bank("r1")]))),
    });
    assert_eq!(runs(&app), Some(1));
}

#[test]
fn a_failed_look_keeps_the_rules_found_before() {
    let mut app = model(vec![account("a", ConnectionState::Connected)]);
    let _ = app.handle_rules(RulesMsg::Looked {
        account_id: "a".into(),
        result: Ok(holding(set(vec![star_bank("r1")]))),
    });
    let _ = app.handle_rules(RulesMsg::Looked {
        account_id: "a".into(),
        result: Err(Failure {
            recovery: neverlight_mail_core::error::Recovery::RetryLater,
            message: "busy".into(),
        }),
    });
    assert_eq!(runs(&app), Some(1));
    assert_eq!(app.rules.failures().count(), 1, "and says why");

    // A failed look with nothing before doesn't hold syncs back.
    let mut fresh = model(vec![account("a", ConnectionState::Connected)]);
    let _ = fresh.handle_rules(RulesMsg::Looked {
        account_id: "a".into(),
        result: Err(Failure {
            recovery: neverlight_mail_core::error::Recovery::RetryLater,
            message: "busy".into(),
        }),
    });
    assert_eq!(runs(&fresh), None);
}

#[test]
fn two_homes_run_nothing() {
    let mut app = model(vec![
        account("a", ConnectionState::Connected),
        account("b", ConnectionState::Connected),
    ]);
    for id in ["a", "b"] {
        let _ = app.handle_rules(RulesMsg::Looked {
            account_id: id.into(),
            result: Ok(holding(set(vec![star_bank("r1")]))),
        });
    }
    assert_eq!(runs(&app), None);
    let Settled::Several(mut homes) = app.rules.settled() else {
        panic!("several expected");
    };
    homes.sort();
    assert_eq!(homes, ["a", "b"]);
}

#[test]
fn the_rules_folder_is_left_out() {
    let folder = |name: &str, role: Option<&str>, parent: Option<&str>| Folder {
        name: name.into(),
        path: name.into(),
        unread_count: 0,
        total_count: 0,
        mailbox_id: format!("mb-{name}"),
        role: role.map(str::to_string),
        sort_order: 0,
        parent_id: parent.map(str::to_string),
        rights: Default::default(),
    };
    let kept = without_rules_folder(vec![
        folder("INBOX", Some("inbox"), None),
        folder("Neverlight", None, None),
        folder("Projects", None, None),
    ]);
    assert_eq!(
        kept.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["INBOX", "Projects"]
    );
    let nested = without_rules_folder(vec![folder("Neverlight", None, Some("mb-Projects"))]);
    assert_eq!(nested.len(), 1, "only the top-level one is ours");
}

fn me() -> Choice {
    Choice {
        account_id: "a".into(),
        identity: ServerIdentity {
            username: "me@example.com".into(),
            account_id: "u1".into(),
        },
        folder_labels: vec!["Bank".into(), "Lists".into()],
        folder_ids: vec!["mb-bank".into(), "mb-lists".into()],
    }
}

fn editor() -> RulesDialog {
    RulesDialog::new(set(vec![star_bank("r1")]), vec![(me(), "Account a".into())])
}

#[test]
fn a_new_rule_gets_an_id_and_core_names_its_problems() {
    let mut dialog = editor();
    assert!(!dialog.edited());
    dialog.apply(Edit::AddRule);
    dialog.apply(Edit::Kind(1, 0, 0));
    let rule = &dialog.draft.rules[1];
    assert!(!rule.id.is_empty() && rule.id != "r1");
    assert_eq!(rule.name, "Rule 2");
    assert_eq!(
        rules::problem_lines(&dialog.draft),
        [
            "Rule 2 (Rule 2): a condition has no text to look for",
            "Rule 2 (Rule 2): a move needs the rule to be for one account",
            "Rule 2 (Rule 2): a move names no folder",
        ]
    );

    dialog.apply(Edit::Value(1, 0, "news@example.org".into()));
    dialog.apply(Edit::Scope(1, 1));
    dialog.apply(Edit::Folder(1, 0, 1));
    assert_eq!(rules::problem_lines(&dialog.draft), Vec::<String>::new());
    assert_eq!(
        dialog.draft.rules[1].actions,
        [Action::Move {
            mailbox: "mb-lists".into()
        }]
    );
    assert_eq!(dialog.scope_index(&dialog.draft.rules[1].scope), Some(1));
    assert!(dialog.edited());

    // Another account's folder doesn't follow the rule there.
    dialog.apply(Edit::Scope(1, 0));
    assert_eq!(
        dialog.draft.rules[1].actions,
        [Action::Move {
            mailbox: String::new()
        }]
    );
    dialog.apply(Edit::Revert);
    assert!(!dialog.edited());
}

#[test]
fn conditions_keep_their_text_across_fields_and_tests() {
    let mut dialog = editor();
    dialog.apply(Edit::Test(0, 0, 1));
    dialog.apply(Edit::Verified(0, 0, true));
    assert_eq!(
        dialog.draft.rules[0].conditions[0],
        Condition::From {
            text: Text::Is("bank.example".into()),
            check: SenderCheck::DmarcPass,
        }
    );
    dialog.apply(Edit::Field(0, 0, 2));
    assert_eq!(
        dialog.draft.rules[0].conditions[0],
        Condition::Subject {
            text: Text::Is("bank.example".into())
        }
    );
    dialog.apply(Edit::Field(0, 0, 4));
    dialog.apply(Edit::Verified(0, 0, true));
    assert_eq!(
        dialog.draft.rules[0].conditions[0],
        Condition::SenderInContacts
    );
    dialog.apply(Edit::RemoveCondition(0, 0));
    dialog.apply(Edit::RemoveCondition(0, 5));
    assert!(dialog.draft.rules[0].conditions.is_empty());
}

#[test]
fn rules_move_and_go() {
    let mut dialog = editor();
    dialog.apply(Edit::AddRule);
    let second = dialog.draft.rules[1].id.clone();
    dialog.apply(Edit::MoveRule(0, Shift::Up));
    dialog.apply(Edit::MoveRule(1, Shift::Down));
    assert_eq!(dialog.draft.rules[1].id, second, "nothing past the ends");
    dialog.apply(Edit::MoveRule(1, Shift::Up));
    assert_eq!(dialog.draft.rules[0].id, second);
    dialog.apply(Edit::RemoveRule(0));
    assert_eq!(dialog.draft.rules.len(), 1);
    assert_eq!(dialog.draft.rules[0].id, "r1");
}

#[test]
fn a_refused_save_keeps_the_edit_and_revert_shows_the_other_apps() {
    let mut app = model(vec![account("a", ConnectionState::Connected)]);
    let _ = app.handle_rules(RulesMsg::Looked {
        account_id: "a".into(),
        result: Ok(holding(set(vec![star_bank("r1")]))),
    });
    app.rules.dialog = Some(editor());
    let _ = app.handle_rules(RulesMsg::Edit(Edit::Name(0, "Mine".into())));
    let _ = app.handle_rules(RulesMsg::Saved {
        account_id: "a".into(),
        set: set(vec![]),
        result: Err("saved from another app first".into()),
    });
    let theirs = set(vec![star_bank("r1"), star_bank("r2")]);
    let _ = app.handle_rules(RulesMsg::Looked {
        account_id: "a".into(),
        result: Ok(holding(theirs.clone())),
    });
    let dialog = app.rules.dialog.as_ref().expect("open");
    assert_eq!(dialog.draft.rules[0].name, "Mine");
    assert_eq!(
        dialog.saving,
        SaveState::Failed("saved from another app first".into())
    );
    assert_eq!(dialog.base, theirs);
    let _ = app.handle_rules(RulesMsg::Edit(Edit::Revert));
    assert_eq!(app.rules.dialog.as_ref().expect("open").draft, theirs);
}

#[test]
fn a_save_goes_to_the_home_or_the_account_picked() {
    let mut app = model(vec![
        account("a", ConnectionState::Connected),
        account("b", ConnectionState::Connected),
    ]);
    for id in ["a", "b"] {
        let _ = app.handle_rules(RulesMsg::Looked {
            account_id: id.into(),
            result: Ok(Found::Nothing(Version::default())),
        });
    }
    let mut dialog = editor();
    let mut b = me();
    b.account_id = "b".into();
    dialog.choices.push(b);
    dialog.apply(Edit::Home(1));
    app.rules.dialog = Some(dialog);
    assert_eq!(app.rules_target().map(|(home, _)| home), Ok("b".into()));

    let _ = app.handle_rules(RulesMsg::Looked {
        account_id: "a".into(),
        result: Ok(Found::Newer { format: 9 }),
    });
    assert!(app.rules_target().is_err(), "a newer set is never replaced");
}

#[test]
fn a_removed_accounts_late_answers_are_dropped() {
    let mut app = model(vec![account("a", ConnectionState::Connected)]);
    let _ = app.handle_rules(RulesMsg::Looked {
        account_id: "gone".into(),
        result: Ok(holding(set(vec![star_bank("r1")]))),
    });
    let _ = app.handle_rules(RulesMsg::Saved {
        account_id: "gone".into(),
        set: set(vec![star_bank("r1")]),
        result: Ok(Version::default()),
    });
    let _ = app.handle_rules(RulesMsg::Looked {
        account_id: "a".into(),
        result: Ok(Found::Nothing(Version::default())),
    });
    assert_eq!(app.rules.settled(), Settled::NoRules);
    assert_eq!(runs(&app), None);
}
