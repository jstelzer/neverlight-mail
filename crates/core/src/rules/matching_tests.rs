use super::*;
use crate::engine::rules::format::Rule;

fn me() -> ServerIdentity {
    ServerIdentity {
        username: "me@example.com".into(),
        account_id: "u1".into(),
    }
}

fn address(name: Option<&str>, email: &str) -> Address {
    Address {
        name: name.map(Into::into),
        email: email.into(),
    }
}

fn pass(domain: &str) -> Dmarc {
    Dmarc::Pass {
        domain: domain.into(),
    }
}

/// The facts of one message; tests change what they look at.
struct Facts {
    account: ServerIdentity,
    from: Vec<Address>,
    to: Vec<Address>,
    subject: String,
    list_id: Option<String>,
    sender: Sender,
    dmarc: Dmarc,
}

impl Facts {
    fn incoming(&self) -> Incoming<'_> {
        Incoming {
            account: &self.account,
            from: &self.from,
            to: &self.to,
            subject: &self.subject,
            list_id: self.list_id.as_deref(),
            sender: self.sender,
            dmarc: &self.dmarc,
        }
    }
}

fn sample_facts() -> Facts {
    Facts {
        account: me(),
        from: vec![address(Some("Bank Billing"), "Billing@Bank.example")],
        to: vec![
            address(None, "me@example.com"),
            address(Some("Lists"), "lists@example.com"),
        ],
        subject: "Your statement is ready".into(),
        list_id: Some("Rust announcements <announce.rust-lang.org>".into()),
        sender: Sender::NotContact,
        dmarc: pass("bank.example"),
    }
}

fn rule(id: &str, conditions: Vec<Condition>, actions: Vec<Action>) -> Rule {
    Rule {
        id: id.into(),
        name: id.into(),
        scope: Scope::Account {
            username: "me@example.com".into(),
            account_id: "u1".into(),
        },
        when: When::All,
        conditions,
        actions,
    }
}

fn set(rules: Vec<Rule>) -> RuleSet {
    RuleSet {
        format: super::super::format::FORMAT,
        rules,
    }
}

fn is(v: &str) -> Text {
    Text::Is(v.into())
}

fn contains(v: &str) -> Text {
    Text::Contains(v.into())
}

fn from(text: Text, check: SenderCheck) -> Condition {
    Condition::From { text, check }
}

fn star() -> Vec<Action> {
    vec![Action::Star]
}

/// Whether a one-rule set with `condition` matches `facts`.
fn matches(condition: Condition, facts: &Facts) -> bool {
    let set = set(vec![rule("r", vec![condition], star())]);
    !sort(&set, &facts.incoming()).matched.is_empty()
}

#[test]
fn from_is_one_whole_address_case_aside() {
    let facts = sample_facts();
    assert!(matches(
        from(is(" billing@bank.EXAMPLE "), SenderCheck::None),
        &facts
    ));
    assert!(!matches(
        from(is("bank.example"), SenderCheck::None),
        &facts
    ));
    assert!(!matches(
        from(is("Bank Billing"), SenderCheck::None),
        &facts
    ));
}

#[test]
fn from_contains_looks_in_addresses_and_names() {
    let facts = sample_facts();
    assert!(matches(
        from(contains("@bank.example"), SenderCheck::None),
        &facts
    ));
    assert!(matches(
        from(contains("billing"), SenderCheck::None),
        &facts
    ));
    assert!(!matches(from(contains("shop"), SenderCheck::None), &facts));
}

#[test]
fn a_dmarc_check_needs_a_pass_for_the_one_senders_domain() {
    let condition = || from(contains("bank.example"), SenderCheck::DmarcPass);
    let mut facts = sample_facts();
    assert!(matches(condition(), &facts));
    for dmarc in [
        pass("other.example"),
        Dmarc::PassUnnamed,
        Dmarc::Result("fail".into()),
        Dmarc::Missing,
        Dmarc::UnknownServer,
    ] {
        facts.dmarc = dmarc.clone();
        assert!(!matches(condition(), &facts), "{dmarc:?}");
    }
    facts.dmarc = pass("bank.example");
    facts.from.push(address(None, "billing@bank.example"));
    assert!(
        !matches(condition(), &facts),
        "two senders: neither vouched for"
    );
}

#[test]
fn a_dmarc_check_matches_only_what_the_pass_vouches_for() {
    let verified = |text| from(text, SenderCheck::DmarcPass);
    let mut facts = sample_facts();
    assert!(matches(verified(is("billing@bank.example")), &facts));
    assert!(matches(verified(contains("bank.example")), &facts));
    assert!(matches(verified(contains("@BANK.example")), &facts));
    assert!(
        !matches(verified(contains("billing")), &facts),
        "not the local part"
    );
    assert!(
        !matches(verified(contains("Bank Billing")), &facts),
        "not the name"
    );
    assert!(
        !matches(verified(contains("ank.example")), &facts),
        "whole labels only"
    );

    facts.from = vec![address(None, "alerts@mail.bank.example")];
    facts.dmarc = pass("mail.bank.example");
    assert!(
        matches(verified(contains("bank.example")), &facts),
        "a domain under it"
    );

    // Senders on evil.test, with evil.test's own pass.
    for (name, email) in [
        (Some("billing@bank.example"), "x@evil.test"),
        (Some("bank.example"), "x@evil.test"),
        (None, "bank.example@evil.test"),
        (None, "billing@bank.example.evil.test"),
    ] {
        facts.from = vec![address(name, email)];
        facts.dmarc = pass(email.rsplit_once('@').map(|(_, d)| d).unwrap_or(""));
        assert!(
            !matches(verified(contains("bank.example")), &facts),
            "{name:?} <{email}>"
        );
        assert!(
            !matches(verified(is("billing@bank.example")), &facts),
            "{name:?} <{email}>"
        );
    }
}

#[test]
fn to_looks_at_every_recipient() {
    let facts = sample_facts();
    assert!(matches(
        Condition::To {
            text: is("lists@example.com")
        },
        &facts
    ));
    assert!(matches(
        Condition::To {
            text: contains("lists")
        },
        &facts
    ));
    assert!(!matches(
        Condition::To {
            text: is("example.com")
        },
        &facts
    ));
}

#[test]
fn subject_is_whole_or_contains() {
    let facts = sample_facts();
    assert!(matches(
        Condition::Subject {
            text: is("your statement is ready")
        },
        &facts
    ));
    assert!(matches(
        Condition::Subject {
            text: contains("STATEMENT")
        },
        &facts
    ));
    assert!(!matches(
        Condition::Subject {
            text: is("statement")
        },
        &facts
    ));
}

#[test]
fn list_id_is_the_id_in_brackets() {
    let mut facts = sample_facts();
    assert!(matches(
        Condition::ListId {
            text: is("announce.rust-lang.org")
        },
        &facts
    ));
    assert!(matches(
        Condition::ListId {
            text: contains("announcements")
        },
        &facts
    ));
    assert!(!matches(
        Condition::ListId {
            text: is("Rust announcements")
        },
        &facts
    ));

    facts.list_id = Some("bare.list.example".into());
    assert!(matches(
        Condition::ListId {
            text: is("bare.list.example")
        },
        &facts
    ));
    facts.list_id = None;
    assert!(!matches(
        Condition::ListId {
            text: contains("list")
        },
        &facts
    ));
}

#[test]
fn sender_in_contacts_is_what_the_caller_found() {
    let mut facts = sample_facts();
    assert!(!matches(Condition::SenderInContacts, &facts));
    facts.sender = Sender::Contact;
    assert!(matches(Condition::SenderInContacts, &facts));
}

#[test]
fn all_needs_every_condition_any_one() {
    let facts = sample_facts();
    let conditions = vec![
        Condition::Subject {
            text: contains("statement"),
        },
        Condition::SenderInContacts,
    ];
    let mut all = rule("all", conditions.clone(), star());
    let mut any = rule("any", conditions, star());
    all.when = When::All;
    any.when = When::Any;
    let outcome = sort(&set(vec![all, any]), &facts.incoming());
    assert_eq!(outcome.matched, vec!["any".to_string()]);
}

#[test]
fn a_rule_for_one_account_skips_the_others() {
    let mut facts = sample_facts();
    let mut everywhere = rule(
        "everywhere",
        vec![Condition::Subject {
            text: contains("statement"),
        }],
        star(),
    );
    everywhere.scope = Scope::AllAccounts;
    let mine = rule(
        "mine",
        vec![Condition::Subject {
            text: contains("statement"),
        }],
        star(),
    );
    let rules = set(vec![mine, everywhere]);

    assert_eq!(
        sort(&rules, &facts.incoming()).matched,
        vec!["mine", "everywhere"]
    );
    facts.account.account_id = "u2".into();
    assert_eq!(sort(&rules, &facts.incoming()).matched, vec!["everywhere"]);
    facts.account = ServerIdentity {
        username: "other@example.com".into(),
        account_id: "u1".into(),
    };
    assert_eq!(
        sort(&rules, &facts.incoming()).matched,
        vec!["everywhere"],
        "same id, another server's user"
    );
}

#[test]
fn the_first_move_wins_and_marks_add_up() {
    let facts = sample_facts();
    let subject = || {
        vec![Condition::Subject {
            text: contains("statement"),
        }]
    };
    let rules = set(vec![
        rule(
            "a",
            subject(),
            vec![
                Action::Move {
                    mailbox: "m-a".into(),
                },
                Action::Star,
            ],
        ),
        rule(
            "b",
            subject(),
            vec![
                Action::MarkRead,
                Action::Move {
                    mailbox: "m-b".into(),
                },
            ],
        ),
        rule("c", subject(), vec![Action::Star]),
    ]);
    assert_eq!(
        sort(&rules, &facts.incoming()),
        Outcome {
            move_to: Some("m-a".into()),
            marks: vec![Mark::Starred, Mark::Read],
            matched: vec!["a".into(), "b".into(), "c".into()],
        }
    );
}

#[test]
fn stop_ends_the_run_after_its_rule() {
    let facts = sample_facts();
    let subject = || {
        vec![Condition::Subject {
            text: contains("statement"),
        }]
    };
    let rules = set(vec![
        rule("a", subject(), vec![Action::Stop, Action::MarkRead]),
        rule("b", subject(), star()),
    ]);
    let outcome = sort(&rules, &facts.incoming());
    assert_eq!(outcome.matched, vec!["a"]);
    assert_eq!(
        outcome.marks,
        vec![Mark::Read],
        "its own rule's actions all apply"
    );
}

#[test]
fn a_rule_with_a_problem_never_runs_the_rest_do() {
    let facts = sample_facts();
    let subject = || {
        vec![Condition::Subject {
            text: contains("statement"),
        }]
    };
    let mut everywhere_move = rule(
        "bad",
        subject(),
        vec![Action::Move {
            mailbox: "m".into(),
        }],
    );
    everywhere_move.scope = Scope::AllAccounts;
    let rules = set(vec![
        everywhere_move,
        rule("good", subject(), star()),
        rule("good", subject(), vec![Action::MarkRead]),
    ]);
    let outcome = sort(&rules, &facts.incoming());
    assert_eq!(outcome.matched, vec!["good"]);
    assert_eq!(outcome.move_to, None);
    assert_eq!(
        outcome.marks,
        vec![Mark::Starred],
        "the repeated id doesn't run"
    );
}

#[test]
fn no_rules_change_nothing() {
    assert_eq!(
        sort(&set(vec![]), &sample_facts().incoming()),
        Outcome::default()
    );
}
