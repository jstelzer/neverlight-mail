use super::*;
use crate::engine::rules::format::{Action, Condition, Rule, Scope, When};

fn rules() -> RuleSet {
    RuleSet {
        rules: vec![Rule {
            id: "r1".into(),
            name: "Contacts".into(),
            scope: Scope::AllAccounts,
            when: When::All,
            conditions: vec![Condition::SenderInContacts],
            actions: vec![Action::Star],
        }],
        ..RuleSet::default()
    }
}

fn held() -> Found {
    Found::Rules {
        set: rules(),
        version: Version::default(),
    }
}

#[test]
fn a_failed_look_keeps_what_was_found() {
    let mut looks = Looks::<String>::default();
    assert!(!looks.looked_at("a"));
    looks.take("a".into(), Ok(held()));
    looks.take("a".into(), Err("busy".into()));
    assert!(looks.looked_at("a"));
    assert_eq!(looks.settled(), Settled::Home("a".into(), held()));
    assert_eq!(looks.failures().count(), 1);
    looks.take("a".into(), Ok(held()));
    assert_eq!(looks.failures().count(), 0, "a look that works clears it");

    looks.take("b".into(), Err("busy".into()));
    assert!(looks.looked_at("b"), "a failure still counts as looked at");
    assert_eq!(looks.version_in("b"), None);
    looks.forget("a");
    assert_eq!(looks.settled(), Settled::NoRules);
}

#[test]
fn a_newer_set_has_no_version_to_save_over() {
    let mut looks = Looks::<String>::default();
    looks.take("a".into(), Ok(Found::Nothing(Version::default())));
    looks.take("b".into(), Ok(Found::Newer { format: 9 }));
    assert_eq!(looks.version_in("a"), Some(Version::default()));
    assert_eq!(looks.version_in("b"), None);
}

#[tokio::test]
async fn syncs_get_the_rules_once_published() {
    let mut looks = Looks::<String>::default();
    let early = looks.watcher();
    assert!(
        early
            .clone()
            .rules(Duration::from_millis(10))
            .await
            .is_none(),
        "unpublished: none, after the wait"
    );
    assert!(!looks.published());
    looks.take("a".into(), Ok(held()));
    looks.publish();
    assert!(looks.published());
    let got = early.rules(Duration::from_millis(10)).await;
    assert_eq!(
        got.as_deref(),
        Some(&rules()),
        "a watcher made before still sees it"
    );

    looks.take("b".into(), Ok(held()));
    looks.publish();
    assert!(
        looks
            .watcher()
            .rules(Duration::from_millis(10))
            .await
            .is_none(),
        "two homes: none run"
    );
}
