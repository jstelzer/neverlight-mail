use cosmic::app::Core;
use neverlight_mail_core::config::{
    AccountCapabilities, AccountConfig, AuthMethod, HistorySync, LayoutConfig,
};
use neverlight_mail_core::rules::{Action, Condition, Rule, Scope, SenderCheck, Text, When};

use neverlight_mail_core::account_identity::ServerIdentity;

use super::editor::{Choice, Edit, SaveState};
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

/// How many rules syncs run; panics while unpublished.
fn runs(app: &AppModel) -> Option<usize> {
    assert!(app.rules.looks.published(), "still unsettled");
    app.rules.settled().runs().map(|r| r.rules.len())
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
    assert!(!app.rules.looks.published(), "b is still connecting");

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
fn dropdown_places_name_accounts_and_folders() {
    let mut dialog = editor();
    assert!(!dialog.edited());
    dialog.apply(Edit::Rule(rules::Edit::Kind(0, 0, rules::Kind::Move)));
    dialog.apply(Edit::Folder(0, 0, 1));
    assert_eq!(
        dialog.draft.rules[0].actions[0],
        Action::Move {
            mailbox: String::new()
        },
        "every account: no folder to pick"
    );
    dialog.apply(Edit::Scope(0, 1));
    dialog.apply(Edit::Folder(0, 0, 1));
    dialog.apply(Edit::Folder(0, 0, 9));
    assert_eq!(
        dialog.draft.rules[0].actions[0],
        Action::Move {
            mailbox: "mb-lists".into()
        }
    );
    assert_eq!(dialog.scope_index(&dialog.draft.rules[0].scope), Some(1));
    assert_eq!(rules::problem_lines(&dialog.draft), Vec::<String>::new());
    dialog.apply(Edit::Scope(0, 5));
    assert_eq!(
        dialog.scope_index(&dialog.draft.rules[0].scope),
        Some(1),
        "no such place"
    );
    assert!(dialog.edited());
    dialog.apply(Edit::Revert);
    assert!(!dialog.edited());
}

#[test]
fn a_refused_save_keeps_the_edit_and_revert_shows_the_other_apps() {
    let mut app = model(vec![account("a", ConnectionState::Connected)]);
    let _ = app.handle_rules(RulesMsg::Looked {
        account_id: "a".into(),
        result: Ok(holding(set(vec![star_bank("r1")]))),
    });
    app.rules.dialog = Some(editor());
    let _ = app.handle_rules(RulesMsg::Edit(Edit::Rule(rules::Edit::Name(
        0,
        "Mine".into(),
    ))));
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
