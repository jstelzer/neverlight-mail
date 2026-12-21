use super::*;

/// The builder fed from `rules`' flat structs, as Swift's editor does.
fn rebuilt(rules: &FfiRules) -> FfiRuleSetBuilder {
    let mut builder = ffi_rule_set_builder();
    for rule in 0..rules.rule_count() {
        builder.add_rule(rules.rule_head(rule));
        for index in 0..rules.condition_count(rule) {
            builder.add_condition(rules.condition(rule, index));
        }
        for index in 0..rules.action_count(rule) {
            builder.add_action(rules.action(rule, index));
        }
    }
    builder
}

#[test]
fn every_field_and_action_survives_the_flat_structs() {
    let fixture = ffi_fixture_rules();
    let builder = rebuilt(&fixture);
    assert_eq!(Some(&builder.set), fixture.set());
    assert_eq!(builder.builder_problems(), Vec::<String>::new());
}

#[test]
fn a_new_rule_gets_an_id_and_its_problems_are_named() {
    let mut builder = ffi_rule_set_builder();
    builder.add_condition(FfiCondition {
        field: FfiConditionField::Subject,
        test: FfiTextTest::Is,
        value: "dropped: no rule yet".into(),
        check: FfiSenderCheck::None,
    });
    builder.add_rule(FfiRuleHead {
        id: " ".into(),
        name: "Bank".into(),
        scope: FfiRuleScope::AllAccounts,
        when: FfiRuleWhen::AnyHolds,
    });
    builder.add_action(FfiRuleAction {
        kind: FfiActionKind::Move,
        mailbox: "m".into(),
    });
    let rule = &builder.set.rules[0];
    assert!(!rule.id.trim().is_empty());
    assert!(rule.conditions.is_empty());
    assert_eq!(
        builder.builder_problems(),
        [
            "Rule 1 (Bank): the rule has no conditions",
            "Rule 1 (Bank): a move needs the rule to be for one account",
        ]
    );
}

#[test]
fn out_of_range_reads_are_blank() {
    let fixture = ffi_fixture_rules();
    assert_eq!(fixture.rule_head(9).id, "");
    assert_eq!(fixture.condition_count(9), 0);
    assert_eq!(fixture.action(0, 9).mailbox, "");
}

#[test]
fn only_readable_rules_are_run() {
    let unreadable = FfiRules {
        found: Found::Unreadable {
            why: "bad".into(),
            version: Version::default(),
        },
    };
    assert!(matches!(
        unreadable.rules_state(),
        FfiRulesState::Unreadable { .. }
    ));
    assert_eq!(unreadable.rule_count(), 0);
    let newer = FfiRules {
        found: Found::Newer { format: 2 },
    };
    assert!(newer.version().is_none(), "never saved over");
}

#[test]
fn the_rules_folder_is_the_plain_top_level_one() {
    assert!(ffi_is_rules_folder(
        "Neverlight".into(),
        "".into(),
        "".into()
    ));
    assert!(!ffi_is_rules_folder(
        "Neverlight".into(),
        "p".into(),
        "".into()
    ));
    assert!(!ffi_is_rules_folder(
        "Neverlight".into(),
        "".into(),
        "inbox".into()
    ));
}
