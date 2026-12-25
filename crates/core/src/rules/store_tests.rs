use std::sync::{Arc, Mutex};

use super::*;
use crate::fake_jmap::FakeJmap;

fn version(ids: &[&str]) -> Version {
    Version::of(ids.iter().map(|s| s.to_string()).collect())
}

/// The rules messages are `ids` (newest first), each in `folder` with a
/// rules.json; the Email state moves on with every read.
fn fake_listing(fake: &FakeJmap, ids: &'static [&'static str], folder: &'static str) {
    let reads = Arc::new(Mutex::new(0));
    fake.on("Email/query", move |_| json!({ "ids": ids }))
        .on("Email/get", move |args| {
            let mut n = reads.lock().expect("reads");
            if args["ids"] == json!([]) {
                *n += 1;
                return json!({ "state": format!("s{n}"), "list": [] });
            }
            // Listed out of order: the query's order counts.
            let list: Vec<Value> = ids
                .iter()
                .rev()
                .map(|id| {
                    json!({
                        "id": id,
                        "mailboxIds": { folder: true },
                        "keywords": { "$seen": true, "$neverlight-rules": true },
                        "attachments": [
                            { "name": "other.txt", "blobId": "b-other" },
                            { "name": "rules.json", "blobId": format!("b-{id}") },
                        ],
                    })
                })
                .collect();
            json!({ "state": format!("s{n}"), "list": list })
        });
}

fn fake_folders(fake: &FakeJmap) {
    fake.on("Mailbox/get", |_| {
        json!({ "list": [
            { "id": "inbox", "name": "Inbox", "role": "inbox" },
            { "id": "trash", "name": "Trash", "role": "trash" },
            { "id": "rules", "name": "Renamed" },
        ] })
    });
}

fn created(id: &str) -> Value {
    json!({ "created": { "r": { "id": id } }, "newState": "after-create" })
}

#[tokio::test]
async fn nothing_stored_is_nothing_with_its_version() {
    let fake = FakeJmap::start().await;
    fake_listing(&fake, &[], "x");
    let found = load(&fake.client()).await.expect("loaded");
    assert_eq!(found, Found::Nothing(version(&[])));
}

#[tokio::test]
async fn a_message_without_its_attachment_is_unreadable() {
    let fake = FakeJmap::start().await;
    fake.on("Email/query", |_| json!({ "ids": ["e1"] }))
        .on("Email/get", |_| {
            json!({ "state": "s", "list": [{
                "id": "e1",
                "mailboxIds": {},
                "keywords": { "$neverlight-rules": true },
                "attachments": [],
            }] })
        });
    let found = load(&fake.client()).await.expect("loaded");
    assert_eq!(
        found,
        Found::Unreadable {
            why: "the rules message has no rules.json".into(),
            version: version(&["e1"]),
        }
    );
}

#[tokio::test]
async fn the_newest_is_read_and_every_one_is_in_the_version() {
    let fake = FakeJmap::start().await;
    fake_listing(&fake, &["new", "old"], "rules");
    let listing = list(&fake.client()).await.expect("listed");
    let ids: Vec<_> = listing.messages.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["new", "old"]);
    assert_eq!(listing.messages[0].blob.as_deref(), Some("b-new"));
    assert_eq!(listing.version(), version(&["old", "new"]));
    let query = &fake.args("Email/query")[0];
    assert_eq!(
        query["filter"],
        json!({ "hasKeyword": "$neverlight-rules" })
    );
}

#[tokio::test]
async fn a_message_the_search_wrongly_found_is_left_out() {
    let fake = FakeJmap::start().await;
    fake.on("Email/query", |_| json!({ "ids": ["seed", "e1"] }))
        .on("Email/get", |_| {
            json!({ "state": "s", "list": [
                { "id": "seed", "mailboxIds": { "inbox": true }, "keywords": { "$seen": true } },
                { "id": "e1", "mailboxIds": { "rules": true },
                  "keywords": { "$neverlight-rules": true }, "attachments": [] },
            ] })
        });
    let listing = list(&fake.client()).await.expect("listed");
    assert_eq!(listing.version(), version(&["e1"]));
}

#[tokio::test]
async fn a_first_save_makes_an_unsubscribed_folder() {
    let fake = FakeJmap::start().await;
    fake_listing(&fake, &[], "x");
    fake_folders(&fake);
    fake.on(
        "Mailbox/set",
        |_| json!({ "created": { "f": { "id": "made" } } }),
    )
    .on("Email/set", |_| created("e1"));

    let saved = commit(&fake.client(), &version(&[]), "blob").await;

    assert_eq!(saved.expect("saved"), version(&["e1"]));
    assert_eq!(
        fake.args("Mailbox/set")[0]["create"]["f"],
        json!({ "name": "Neverlight", "isSubscribed": false })
    );
    let set = &fake.args("Email/set")[0];
    assert_eq!(set["ifInState"], "s1");
    assert!(set.get("destroy").is_none());
    let made = &set["create"]["r"];
    assert_eq!(made["mailboxIds"], json!({ "made": true }));
    assert_eq!(made["keywords"]["$neverlight-rules"], true);
    assert_eq!(made["attachments"][0]["blobId"], "blob");
    assert_eq!(made["attachments"][0]["name"], "rules.json");
}

#[tokio::test]
async fn a_save_replaces_every_copy_in_their_folder() {
    let fake = FakeJmap::start().await;
    fake_listing(&fake, &["new", "old"], "rules");
    fake_folders(&fake);
    fake.on("Email/set", |args| match args.get("destroy") {
        Some(ids) => json!({ "destroyed": ids }),
        None => created("e3"),
    });

    let saved = commit(&fake.client(), &version(&["new", "old"]), "blob").await;

    assert_eq!(saved.expect("saved"), version(&["e3"]));
    let set = &fake.args("Email/set")[0];
    assert!(set.get("destroy").is_none());
    let cleanup = &fake.args("Email/set")[1];
    assert_eq!(cleanup["destroy"], json!(["new", "old"]));
    assert_eq!(cleanup["ifInState"], "after-create");
    assert!(cleanup.get("create").is_none());
    assert_eq!(
        set["create"]["r"]["mailboxIds"],
        json!({ "rules": true }),
        "renamed, still ours"
    );
    assert!(fake.args("Mailbox/set").is_empty(), "no new folder");
}

#[tokio::test]
async fn another_apps_save_stops_this_one() {
    let fake = FakeJmap::start().await;
    fake_listing(&fake, &["theirs"], "rules");

    let saved = commit(&fake.client(), &version(&["mine"]), "blob").await;

    assert!(matches!(saved, Err(SaveError::Changed)), "{saved:?}");
    assert!(fake.args("Email/set").is_empty(), "nothing written");

    let saved = commit(&fake.client(), &version(&[]), "blob").await;
    assert!(
        matches!(saved, Err(SaveError::Changed)),
        "a first save after another app's first: {saved:?}"
    );
}

#[tokio::test]
async fn a_changed_state_is_read_again() {
    let fake = FakeJmap::start().await;
    fake_listing(&fake, &["old"], "rules");
    fake_folders(&fake);
    let tries = Arc::new(Mutex::new(0));
    fake.on_result("Email/set", move |args| {
        if let Some(ids) = args.get("destroy") {
            return Ok(json!({"destroyed":ids}));
        }
        let mut n = tries.lock().expect("tries");
        *n += 1;
        match *n {
            1 => Err(json!({ "type": "stateMismatch" })),
            _ => Ok(created("e2")),
        }
    });

    let saved = commit(&fake.client(), &version(&["old"]), "blob").await;

    assert_eq!(saved.expect("saved"), version(&["e2"]));
    let states: Vec<_> = fake
        .args("Email/set")
        .iter()
        .map(|a| a["ifInState"].clone())
        .collect();
    assert_eq!(
        states,
        [json!("s1"), json!("s2"), json!("after-create")],
        "the second in the state read again"
    );
}

#[tokio::test]
async fn a_state_that_keeps_changing_fails_the_save() {
    let fake = FakeJmap::start().await;
    fake_listing(&fake, &["old"], "rules");
    fake_folders(&fake);
    fake.on_result("Email/set", |_| Err(json!({ "type": "stateMismatch" })));

    let saved = commit(&fake.client(), &version(&["old"]), "blob").await;

    assert!(
        matches!(
            saved,
            Err(SaveError::Jmap(JmapError::Method {
                kind: MethodErrorKind::StateMismatch,
                ..
            }))
        ),
        "{saved:?}"
    );
    assert_eq!(fake.args("Email/set").len(), ATTEMPTS);
}

#[tokio::test]
async fn a_copy_left_behind_stays_in_the_version() {
    let fake = FakeJmap::start().await;
    fake_listing(&fake, &["a", "b"], "rules");
    fake_folders(&fake);
    fake.on("Email/set", |args| {
        if args.get("create").is_some() {
            return created("c");
        }
        json!({
            "destroyed": [],
            "notDestroyed": {
                "a": { "type": "notFound" },
                "b": { "type": "forbidden" },
            },
        })
    });

    let saved = commit(&fake.client(), &version(&["a", "b"]), "blob").await;

    assert_eq!(saved.expect("saved"), version(&["b", "c"]));
}

#[tokio::test]
async fn a_refused_create_is_the_servers_reason() {
    let fake = FakeJmap::start().await;
    fake_listing(&fake, &["old"], "rules");
    fake_folders(&fake);
    fake.on(
        "Email/set",
        |_| json!({ "notCreated": { "r": { "type": "overQuota" } } }),
    );

    let saved = commit(&fake.client(), &version(&["old"]), "blob").await;
    assert!(
        fake.args("Email/set")
            .iter()
            .all(|args| args.get("destroy").is_none()),
        "a refused create must leave the old rules alone"
    );
    assert!(
        matches!(saved, Err(SaveError::Jmap(JmapError::SetFailed { .. }))),
        "{saved:?}"
    );
}

#[test]
fn the_folder_is_ours_unless_its_a_system_one() {
    let mailboxes = vec![
        json!({ "id": "trash", "name": "Trash", "role": "trash" }),
        json!({ "id": "nested", "name": "Neverlight", "parentId": "work" }),
        json!({ "id": "named", "name": "Neverlight" }),
        json!({ "id": "renamed", "name": "Rules" }),
    ];
    let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        choose_folder(&mailboxes, &ids(&["renamed"])).as_deref(),
        Some("renamed")
    );
    assert_eq!(
        choose_folder(&mailboxes, &ids(&["trash"])).as_deref(),
        Some("named"),
        "out of Trash"
    );
    assert_eq!(choose_folder(&mailboxes, &[]).as_deref(), Some("named"));
    assert_eq!(
        choose_folder(&mailboxes[..2], &[]),
        None,
        "only a top-level one"
    );
}

#[test]
fn a_problem_stops_a_save_before_anything_is_sent() {
    let mut set = RuleSet::default();
    set.rules.push(crate::engine::rules::format::Rule {
        id: "r".into(),
        name: "r".into(),
        scope: crate::engine::rules::format::Scope::AllAccounts,
        when: crate::engine::rules::format::When::All,
        conditions: vec![],
        actions: vec![],
    });
    let saved = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime")
        .block_on(async {
            let fake = FakeJmap::start().await;
            let saved = save(&fake.client(), &version(&[]), &set).await;
            (saved, fake.requests().len())
        });
    assert!(
        matches!(saved.0, Err(SaveError::Problems(_))),
        "{:?}",
        saved.0
    );
    assert_eq!(saved.1, 0, "nothing sent");
}

#[test]
fn only_a_top_level_plain_neverlight_is_the_rules_folder() {
    assert!(is_rules_folder("Neverlight", None, None));
    assert!(is_rules_folder("Neverlight", Some(""), Some("")));
    assert!(!is_rules_folder("Neverlight", Some("work"), None));
    assert!(!is_rules_folder("Neverlight", None, Some("archive")));
    assert!(!is_rules_folder("neverlight", None, None));
    assert!(!is_rules_folder("Rules", None, None));
}

#[tokio::test]
async fn a_cleanup_conflict_does_not_repeat_a_successful_create() {
    let fake = FakeJmap::start().await;
    fake_listing(&fake, &["old"], "rules");
    fake_folders(&fake);
    fake.on_result("Email/set", |args| match args.get("create") {
        Some(_) => Ok(created("new")),
        None => Err(json!({"type": "stateMismatch"})),
    });
    let saved = commit(&fake.client(), &version(&["old"]), "blob").await;
    assert_eq!(saved.expect("saved"), version(&["new", "old"]));
    assert_eq!(fake.args("Email/set").len(), 2);
}
