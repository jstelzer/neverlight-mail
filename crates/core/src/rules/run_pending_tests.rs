//! New mail stays with the cache until the rules covered it (#388): a run
//! that fails, or rules not known yet, leave it for the next sync.

use super::tests::{ACCOUNT, cache, email, from_bank, me, rule, rules};
use super::*;
use crate::engine::rules::format::Action;
use crate::engine::rules::looks::{Looks, sort_created};
use crate::engine::rules::store::Version;
use crate::engine::session::JmapSession;
use crate::engine::store::{BatchCreated, StateBase};
use crate::engine::sync::{EmailChanges, sync_email_changes};
use crate::fake_jmap::{FakeJmap, Fault};

/// A server whose first sync finds `created` new, and later ones nothing.
/// Every message is from the bank, in the Inbox; the sync itself gets no
/// summaries, only the IDs.
async fn server(created: &[&str]) -> (FakeJmap, CacheHandle) {
    let fake = FakeJmap::start().await;
    let created: Vec<String> = created.iter().map(|id| (*id).to_owned()).collect();
    fake.on("Email/changes", move |args| {
        let since = args["sinceState"].as_str().expect("sinceState");
        let (state, created) = match since {
            "e1" => ("e2", created.clone()),
            other => (other, Vec::new()),
        };
        json!({ "newState": state, "created": created, "updated": [], "destroyed": [],
                "hasMoreChanges": false })
    })
    .on("Mailbox/query", |_| json!({ "ids": ["inbox"] }))
    .on("Email/get", |args| {
        let sorting = args["properties"]
            .as_array()
            .is_some_and(|p| p.contains(&json!("header:List-Id:asText")));
        let rows: Vec<Value> = args["ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|_| sorting)
            .map(|id| {
                email(
                    id.as_str().expect("id"),
                    "billing@bank.example",
                    "inbox",
                    json!({}),
                )
            })
            .collect();
        json!({ "state": "s", "list": rows })
    })
    .on("Email/set", |args| json!({ "updated": args["update"] }));
    let cache = cache().await;
    cache
        .delta_email_batch(
            ACCOUNT.into(),
            vec![],
            vec![],
            StateBase(None),
            "e1".into(),
            BatchCreated::Last(vec![]),
        )
        .await
        .expect("first state");
    (fake, cache)
}

async fn sync(client: &JmapClient, cache: &CacheHandle) -> EmailChanges {
    sync_email_changes(client, cache, ACCOUNT)
        .await
        .expect("sync")
}

fn created(changes: &EmailChanges) -> &[String] {
    match changes {
        EmailChanges::Applied { created, .. } => created,
        other => panic!("not applied: {other:?}"),
    }
}

fn star_the_bank() -> RuleSet {
    rules(vec![rule("bank", vec![from_bank()], vec![Action::Star])])
}

async fn sort(
    client: &JmapClient,
    cache: &CacheHandle,
    set: &RuleSet,
    ids: &[String],
) -> Result<Sorted, JmapError> {
    let identity = me();
    let run = Run {
        client,
        cache,
        account_id: ACCOUNT,
        identity: &identity,
        rules: set,
    };
    sort_new(&run, ids).await
}

#[tokio::test]
async fn a_failed_run_is_retried_by_a_sync_that_finds_nothing_new() {
    let (fake, cache) = server(&["M1", "M2"]).await;
    let client = fake.client();
    let set = star_the_bank();
    let found = sync(&client, &cache).await;
    assert_eq!(created(&found), ["M1", "M2"]);

    fake.fail("Email/get", Fault::Method("serverFail"));
    sort(&client, &cache, &set, created(&found))
        .await
        .expect_err("the run fails");
    assert!(fake.args("Email/set").is_empty());

    let again = sync(&client, &cache).await;
    assert_eq!(created(&again), ["M1", "M2"], "still waiting");
    let sorted = sort(&client, &cache, &set, created(&again))
        .await
        .expect("sorted");
    assert_eq!(sorted.done.len(), 2);

    let after = sync(&client, &cache).await;
    assert!(created(&after).is_empty(), "sorted once");
}

#[tokio::test]
async fn what_a_run_covered_isnt_sorted_again() {
    let (fake, cache) = server(&["matched", "refused", "other"]).await;
    fake.on("Email/get", |_| {
        json!({ "state": "s", "list": [
            email("matched", "billing@bank.example", "inbox", json!({})),
            email("refused", "billing@bank.example", "inbox", json!({})),
            email("other", "friend@example.com", "inbox", json!({})),
        ] })
    })
    .on("Email/set", |_| {
        json!({ "updated": { "matched": null },
                "notUpdated": { "refused": { "type": "tooManyKeywords" } } })
    });
    let client = fake.client();
    let found = sync(&client, &cache).await;

    let sorted = sort(&client, &cache, &star_the_bank(), created(&found))
        .await
        .expect("sorted");
    assert_eq!(sorted.done.len(), 1);
    assert_eq!(sorted.failed.len(), 1, "reported");

    let after = sync(&client, &cache).await;
    assert!(
        created(&after).is_empty(),
        "no match and a refusal aren't tried again"
    );
}

#[tokio::test]
async fn a_run_that_fails_part_way_keeps_what_it_didnt_reach() {
    let (fake, cache) = server(&["M1", "M2", "M3"]).await;
    let session = JmapSession {
        max_objects_in_get: 5,
        max_objects_in_set: 2,
        ..JmapSession::for_test(fake.base())
    };
    let client = crate::test_http::client(fake.base(), session);
    let found = sync(&client, &cache).await;

    fake.pass("Email/get")
        .fail("Email/get", Fault::Method("serverFail"));
    sort(&client, &cache, &star_the_bank(), created(&found))
        .await
        .expect_err("the second part fails");

    let again = sync(&client, &cache).await;
    assert_eq!(created(&again), ["M3"]);
}

#[tokio::test]
async fn mail_waits_while_the_rules_arent_known_and_no_rules_lets_it_go() {
    let (fake, cache) = server(&["M1"]).await;
    let client = fake.client();
    let mut looks = Looks::<String>::default();
    looks.take("home".into(), Err("busy".into()));
    looks.publish();

    let found = sync(&client, &cache).await;
    let lines = sort_created(&client, &cache, ACCOUNT, &found, looks.watcher()).await;
    assert!(lines.is_empty());
    let again = sync(&client, &cache).await;
    assert_eq!(
        created(&again),
        ["M1"],
        "the home couldn't be read: it waits"
    );

    looks.take("home".into(), Ok(Found::Nothing(Version::default())));
    looks.publish();
    let lines = sort_created(&client, &cache, ACCOUNT, &again, looks.watcher()).await;
    assert!(lines.is_empty());
    let after = sync(&client, &cache).await;
    assert!(
        created(&after).is_empty(),
        "no rules: rules made later don't sort it"
    );
    assert!(fake.args("Email/set").is_empty());
}

#[tokio::test]
async fn an_empty_set_lets_new_mail_go() {
    let (fake, cache) = server(&["M1"]).await;
    let client = fake.client();
    let found = sync(&client, &cache).await;

    let sorted = sort(&client, &cache, &rules(vec![]), created(&found))
        .await
        .expect("nothing to run");
    assert_eq!(sorted, Sorted::default());

    let after = sync(&client, &cache).await;
    assert!(created(&after).is_empty());
    assert!(fake.args("Mailbox/query").is_empty(), "nothing was read");
}
