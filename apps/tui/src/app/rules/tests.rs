use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::error::{Failure, Recovery};
use neverlight_mail_core::rules::{Action, Rule, RuleSet, Scope, Settled, Version, When};
use neverlight_mail_core::session::JmapSession;

use super::panel::Editable;
use super::*;
use crate::app::test_support::{app, folder};

fn offline() -> JmapClient {
    let session = JmapSession::for_test("not a url");
    JmapClient::new("not a url".into(), &session, "Bearer x".into()).expect("client")
}

fn star_everything() -> RuleSet {
    RuleSet {
        rules: vec![Rule {
            id: "r1".into(),
            name: "Star".into(),
            scope: Scope::AllAccounts,
            when: When::Any,
            conditions: Vec::new(),
            actions: vec![Action::Star],
        }],
        ..RuleSet::default()
    }
}

fn looked(app: &mut App, account: &str, found: Found) {
    app.apply_rules(RulesResult::Looked {
        account_id: account.into(),
        result: Ok(found),
    });
}

fn connected(accounts: &[&str]) -> App {
    let mut app = app(accounts.iter().map(|a| (*a, Vec::new())).collect());
    for account in &mut app.accounts {
        account.client = Some(offline());
    }
    app
}

#[tokio::test]
async fn syncs_wait_for_every_connected_account() {
    let mut app = connected(&["a", "b", "c"]);
    app.accounts[2].client = None;
    looked(&mut app, "a", Found::Nothing(Version::default()));
    assert!(!app.rules.looks.published(), "b is still to be looked at");
    looked(&mut app, "nobody", Found::Nothing(Version::default()));
    assert!(
        !app.rules.looks.published(),
        "an account not here doesn't count"
    );
    app.apply_rules(RulesResult::Looked {
        account_id: "b".into(),
        result: Err(Failure {
            recovery: Recovery::RetryLater,
            message: "busy".into(),
        }),
    });
    assert!(
        app.rules.looks.published(),
        "a failed look counts; c isn't connected"
    );
    assert!(app.rules.looks.settled().runs().is_none());
    looked(
        &mut app,
        "b",
        Found::Rules {
            set: star_everything(),
            version: Version::default(),
        },
    );
    assert_eq!(app.rules.looks.settled().runs(), Some(&star_everything()));
}

#[tokio::test]
async fn s_opens_the_panel_and_a_save_goes_where_it_was_asked() {
    let mut app = connected(&["a", "b"]);
    looked(&mut app, "a", Found::Nothing(Version::default()));
    looked(&mut app, "b", Found::Nothing(Version::default()));
    app.handle_key(KeyEvent::new(KeyCode::Char('S'), KeyModifiers::SHIFT));
    let panel = app.rules.panel.as_ref().expect("open");
    assert_eq!(panel.step, PanelStep::Loading);

    let choice = |id: &str| panel::Choice {
        account_id: id.into(),
        label: id.into(),
        identity: neverlight_mail_core::account_identity::ServerIdentity::of_client(&offline()),
        folders: Vec::new(),
    };
    app.apply_rules(RulesResult::Choices(vec![choice("a"), choice("b")]));
    assert_eq!(app.rules.panel.as_ref().unwrap().step, PanelStep::Editing);
    for code in [KeyCode::Char('a'), KeyCode::Char('n'), KeyCode::Esc] {
        app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
    }
    app.apply_rules(RulesResult::Saved {
        account_id: "b".into(),
        set: star_everything(),
        result: Ok(Version::default()),
    });
    let panel = app.rules.panel.as_ref().unwrap();
    assert_eq!(panel.base, star_everything());
    assert_eq!(app.rules.looks.settled().runs(), Some(&star_everything()));
    assert!(matches!(app.rules.looks.settled(), Settled::Home(home, _) if home == "b"));
    assert_eq!(app.status, "Sorting rules saved");
}

#[tokio::test]
async fn a_refused_save_keeps_the_edit_and_u_shows_theirs() {
    let mut app = connected(&["a"]);
    looked(&mut app, "a", Found::Nothing(Version::default()));
    app.open_rules();
    app.apply_rules(RulesResult::Choices(Vec::new()));
    app.handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
    let mine = app.rules.panel.as_ref().unwrap().draft.clone();
    app.apply_rules(RulesResult::Saved {
        account_id: "a".into(),
        set: mine.clone(),
        result: Err("saved from another app first".into()),
    });
    let theirs = star_everything();
    looked(
        &mut app,
        "a",
        Found::Rules {
            set: theirs.clone(),
            version: Version::default(),
        },
    );
    let panel = app.rules.panel.as_ref().unwrap();
    assert_eq!(panel.draft, mine, "the edit is kept");
    assert_eq!(panel.base, theirs);
    assert!(panel.error.as_deref().unwrap().contains("another app"));
    for code in [KeyCode::Esc, KeyCode::Char('u')] {
        app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
    }
    assert_eq!(app.rules.panel.as_ref().unwrap().draft, theirs);
}

#[tokio::test]
async fn several_homes_lock_the_panel_and_refuse_a_save() {
    let mut app = connected(&["a", "b"]);
    for account in ["a", "b"] {
        looked(
            &mut app,
            account,
            Found::Rules {
                set: star_everything(),
                version: Version::default(),
            },
        );
    }
    assert_eq!(app.rules_editable(), Editable::No);
    assert!(app.rules.looks.settled().runs().is_none(), "none run");
    app.open_rules();
    app.apply_rules(RulesResult::Choices(Vec::new()));
    app.handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
    assert!(app.rules.panel.as_ref().unwrap().draft.rules.is_empty());
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(app.rules.panel.is_none());
}

#[test]
fn the_rules_folder_isnt_listed() {
    let mut neverlight = folder("mb-rules", "Neverlight", None);
    neverlight.path = "Neverlight".into();
    let mut app = app(vec![("a", Vec::new())]);
    app.set_folders(
        0,
        vec![folder("mb-inbox", "Inbox", Some("inbox")), neverlight],
    );
    let names: Vec<&str> = app.accounts[0]
        .folders
        .iter()
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(names, ["Inbox"]);
}
