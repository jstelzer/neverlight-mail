use std::sync::{Arc, Mutex};

use super::*;
use crate::engine::contacts::{BookChanges, Card, Replace};
use crate::engine::rules::format::{Action, Condition, Rule, Scope, SenderCheck, Text, When};
use crate::engine::rules::store::Version;
use crate::engine::store::StateBase;
use crate::fake_jmap::FakeJmap;

pub(super) const ACCOUNT: &str = "acct";

pub(super) fn me() -> ServerIdentity {
    ServerIdentity {
        username: "me@example.com".into(),
        account_id: "u1".into(),
    }
}

pub(super) fn rule(id: &str, conditions: Vec<Condition>, actions: Vec<Action>) -> Rule {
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

pub(super) fn from_bank() -> Condition {
    Condition::From {
        text: Text::Contains("bank.example".into()),
        check: SenderCheck::None,
    }
}

pub(super) fn rules(rules: Vec<Rule>) -> RuleSet {
    RuleSet {
        rules,
        ..RuleSet::default()
    }
}

pub(super) fn email(id: &str, from: &str, mailbox: &str, keywords: Value) -> Value {
    json!({
        "id": id,
        "mailboxIds": { mailbox: true },
        "keywords": keywords,
        "from": [{ "name": null, "email": from }],
        "to": [{ "name": "Me", "email": "me@example.com" }],
        "cc": null,
        "subject": "Your statement",
        "header:List-Id:asText": null,
        "header:Authentication-Results:asText:all": [],
    })
}

/// The Inbox is `inbox`; Email/get answers `emails`, the state moving on
/// with every read.
pub(super) fn fake_mail(fake: &FakeJmap, emails: Vec<Value>) {
    let reads = Arc::new(Mutex::new(0));
    fake.on("Mailbox/query", |_| json!({ "ids": ["inbox"] }))
        .on("Email/get", move |_| {
            let mut n = reads.lock().expect("reads");
            *n += 1;
            json!({ "state": format!("s{n}"), "list": emails.clone() })
        });
}

pub(super) async fn cache() -> CacheHandle {
    CacheHandle::open_in_memory().expect("cache")
}

async fn sort_with(fake: &FakeJmap, cache: &CacheHandle, set: &RuleSet, ids: &[&str]) -> Sorted {
    let client = fake.client();
    let identity = me();
    let run = Run {
        client: &client,
        cache,
        account_id: ACCOUNT,
        identity: &identity,
        rules: set,
    };
    let ids: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
    sort_new(&run, &ids).await.expect("sorted")
}

#[tokio::test]
async fn new_inbox_mail_is_moved_marked_and_handled_in_one_set() {
    let fake = FakeJmap::start().await;
    fake_mail(
        &fake,
        vec![
            email("e1", "billing@bank.example", "inbox", json!({})),
            email("e2", "friend@example.com", "inbox", json!({})),
        ],
    );
    fake.on("Email/set", |_| json!({ "updated": { "e1": null } }));
    let set = rules(vec![rule(
        "bank",
        vec![from_bank()],
        vec![
            Action::Move {
                mailbox: "m-bank".into(),
            },
            Action::Star,
        ],
    )]);

    let sorted = sort_with(&fake, &cache().await, &set, &["e1", "e2"]).await;

    assert_eq!(sorted.failed, vec![]);
    let ids: Vec<_> = sorted.done.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["e1"], "e2 matched nothing: left as it is");
    let sent = &fake.args("Email/set")[0];
    assert_eq!(sent["ifInState"], "s1");
    assert_eq!(
        sent["update"],
        json!({ "e1": {
            "keywords/$neverlight-sorted": true,
            "keywords/$flagged": true,
            "mailboxIds/inbox": null,
            "mailboxIds/m-bank": true,
        } })
    );
}

#[tokio::test]
async fn handled_mail_and_mail_outside_the_inbox_are_left_alone() {
    let fake = FakeJmap::start().await;
    fake_mail(
        &fake,
        vec![
            email(
                "e1",
                "billing@bank.example",
                "inbox",
                json!({ "$neverlight-sorted": true }),
            ),
            email("e2", "billing@bank.example", "filed", json!({})),
        ],
    );
    let set = rules(vec![rule(
        "bank",
        vec![from_bank()],
        vec![Action::MarkRead],
    )]);

    let sorted = sort_with(&fake, &cache().await, &set, &["e1", "e2"]).await;

    assert_eq!(sorted, Sorted::default());
    assert!(fake.args("Email/set").is_empty());
}

#[tokio::test]
async fn nothing_is_asked_with_no_rules_or_no_new_mail() {
    let fake = FakeJmap::start().await;
    let cache = cache().await;
    let set = rules(vec![rule(
        "bank",
        vec![from_bank()],
        vec![Action::MarkRead],
    )]);
    assert_eq!(sort_with(&fake, &cache, &set, &[]).await, Sorted::default());
    assert_eq!(
        sort_with(&fake, &cache, &rules(vec![]), &["e1"]).await,
        Sorted::default()
    );
    assert!(fake.requests().is_empty());
}

#[tokio::test]
async fn the_sender_is_looked_up_in_the_accounts_contacts() {
    let fake = FakeJmap::start().await;
    fake_mail(
        &fake,
        vec![
            email("e1", "Ada@Example.com", "inbox", json!({})),
            email("e2", "stranger@example.com", "inbox", json!({})),
        ],
    );
    fake.on("Email/set", |_| json!({ "updated": { "e1": null } }));
    let cache = cache().await;
    let saved = cache
        .save_contact_book(
            ACCOUNT.into(),
            "book".into(),
            BookChanges {
                replace: Replace::All,
                upsert: vec![Card {
                    id: "c1".into(),
                    name: "Ada".into(),
                    emails: vec!["ada@example.com".into()],
                }],
                destroyed: vec![],
                state: "b1".into(),
                base: StateBase(None),
            },
        )
        .await;
    assert!(saved.is_ok(), "{saved:?}");
    let set = rules(vec![rule(
        "known",
        vec![Condition::SenderInContacts],
        vec![Action::MarkRead],
    )]);

    sort_with(&fake, &cache, &set, &["e1", "e2"]).await;

    let update = &fake.args("Email/set")[0]["update"];
    assert_eq!(
        update,
        &json!({ "e1": { "keywords/$neverlight-sorted": true, "keywords/$seen": true } })
    );
}

#[tokio::test]
async fn a_verified_rule_never_matches_on_a_server_it_cant_read() {
    // The fake is on 127.0.0.1: no known provider, so no sender check.
    let fake = FakeJmap::start().await;
    let mut mail = email("e1", "billing@bank.example", "inbox", json!({}));
    mail["header:Authentication-Results:asText:all"] =
        json!(["mx.example; dmarc=pass header.from=bank.example"]);
    fake_mail(&fake, vec![mail]);
    let set = rules(vec![rule(
        "bank",
        vec![Condition::From {
            text: Text::Contains("bank.example".into()),
            check: SenderCheck::DmarcPass,
        }],
        vec![Action::MarkRead],
    )]);

    let sorted = sort_with(&fake, &cache().await, &set, &["e1"]).await;

    assert_eq!(sorted, Sorted::default());
    assert!(fake.args("Email/set").is_empty());
}

#[tokio::test]
async fn another_clients_sort_first_is_read_again_and_left() {
    let fake = FakeJmap::start().await;
    let reads = Arc::new(Mutex::new(0));
    fake.on("Mailbox/query", |_| json!({ "ids": ["inbox"] }))
        .on("Email/get", move |_| {
            let mut n = reads.lock().expect("reads");
            *n += 1;
            // Handled elsewhere between the first read and the set.
            let keywords = match *n {
                1 => json!({}),
                _ => json!({ "$neverlight-sorted": true }),
            };
            json!({ "state": format!("s{n}"), "list": [
                email("e1", "billing@bank.example", "inbox", keywords),
            ] })
        })
        .on_result("Email/set", |_| Err(json!({ "type": "stateMismatch" })));
    let set = rules(vec![rule(
        "bank",
        vec![from_bank()],
        vec![Action::MarkRead],
    )]);

    let sorted = sort_with(&fake, &cache().await, &set, &["e1"]).await;

    assert_eq!(sorted, Sorted::default());
    assert_eq!(fake.args("Email/set").len(), 1, "not sent again");
    assert_eq!(fake.args("Email/get").len(), 2);
}

#[tokio::test]
async fn a_refused_change_is_reported() {
    let fake = FakeJmap::start().await;
    fake_mail(
        &fake,
        vec![email("e1", "billing@bank.example", "inbox", json!({}))],
    );
    fake.on("Email/set", |_| {
        json!({ "notUpdated": { "e1": {
            "type": "invalidProperties", "description": "no mailbox m-gone" } } })
    });
    let set = rules(vec![rule(
        "bank",
        vec![from_bank()],
        vec![Action::Move {
            mailbox: "m-gone".into(),
        }],
    )]);

    let sorted = sort_with(&fake, &cache().await, &set, &["e1"]).await;

    assert_eq!(sorted.done, vec![]);
    assert_eq!(
        sorted.failed,
        vec![NotSorted {
            email_id: "e1".into(),
            why: "invalidProperties: no mailbox m-gone".into(),
        }]
    );
}

#[test]
fn a_move_to_the_inbox_only_marks() {
    let outcome = Outcome {
        move_to: Some("inbox".into()),
        marks: vec![Mark::Read],
        matched: vec!["r".into()],
    };
    assert_eq!(
        Value::Object(patch("inbox", &outcome)),
        json!({ "keywords/$neverlight-sorted": true, "keywords/$seen": true })
    );
}

/// A fake account holding `rules` rules messages.
async fn account(rules: usize) -> FakeJmap {
    let fake = FakeJmap::start().await;
    let ids: Vec<String> = (0..rules).map(|n| format!("r{n}")).collect();
    let list: Vec<Value> = ids
        .iter()
        .map(|id| json!({ "id": id, "mailboxIds": {}, "keywords": { "$neverlight-rules": true } }))
        .collect();
    fake.on("Email/query", move |_| json!({ "ids": ids }))
        .on("Email/get", move |_| json!({ "state": "s", "list": list }));
    fake
}

#[tokio::test]
async fn home_is_the_account_holding_the_rules() {
    let (a, b, c) = (account(0).await, account(1).await, account(2).await);
    let (a, b, c) = (a.client(), b.client(), c.client());
    assert_eq!(find_home(&[&a]).await.expect("found"), Home::Nothing);
    assert_eq!(find_home(&[&a, &b]).await.expect("found"), Home::One(1));
    assert_eq!(
        find_home(&[&b, &a, &c]).await.expect("found"),
        Home::Several(vec![0, 2])
    );
}

#[test]
fn the_home_is_the_one_account_holding_rules() {
    let nothing = || Found::Nothing(Version::default());
    let held = Found::Rules {
        set: rules(vec![rule("r1", vec![from_bank()], vec![Action::Star])]),
        version: Version::default(),
    };
    assert_eq!(
        settle(vec![("a", nothing()), ("b", nothing())]),
        Settled::NoRules
    );
    let home = settle(vec![("a", nothing()), ("b", held.clone())]);
    assert_eq!(home, Settled::Home("b", held.clone()));
    assert_eq!(home.runs().map(|set| set.rules.len()), Some(1));

    let newer = Found::Newer { format: 9 };
    assert_eq!(
        settle(vec![("a", newer.clone())]).runs(),
        None,
        "a newer set never runs"
    );
    let unreadable = Found::Unreadable {
        why: "bad".into(),
        version: Version::default(),
    };
    assert_eq!(
        settle(vec![("a", held), ("b", nothing()), ("c", unreadable)]),
        Settled::Several(vec!["a", "c"]),
        "an unreadable set still holds the account"
    );
    assert_eq!(Settled::<&str>::Several(vec!["a", "c"]).runs(), None);
}

#[tokio::test]
async fn sort_respects_set_limit() {
    use crate::engine::session::JmapSession;
    let fake = FakeJmap::start().await;
    let session = JmapSession {
        max_objects_in_get: 5,
        max_objects_in_set: 2,
        ..JmapSession::for_test(fake.base())
    };
    let client = crate::test_http::client(fake.base(), session);
    fake.on("Mailbox/query", |_| json!({"ids":["inbox"]}))
        .on("Email/get", |args| {
            let rows: Vec<_> = args["ids"]
                .as_array()
                .expect("fixture")
                .iter()
                .map(|id| {
                    email(
                        id.as_str().expect("fixture"),
                        "me@bank.example",
                        "inbox",
                        json!({}),
                    )
                })
                .collect();
            json!({"state":"s","list":rows})
        })
        .on("Email/set", |args| json!({"updated":args["update"]}));
    let cache = cache().await;
    let identity = me();
    let set = rules(vec![rule("x", vec![from_bank()], vec![Action::Star])]);
    let run = Run {
        client: &client,
        cache: &cache,
        account_id: ACCOUNT,
        identity: &identity,
        rules: &set,
    };
    let sorted = sort_new(&run, &["M1".into(), "M2".into(), "M3".into()])
        .await
        .expect("fixture");
    assert_eq!(sorted.done.len(), 3);
    let sizes: Vec<_> = fake
        .args("Email/set")
        .iter()
        .map(|a| a["update"].as_object().expect("fixture").len())
        .collect();
    assert_eq!(sizes, [2, 1], "maxObjectsInSet is two");
}
