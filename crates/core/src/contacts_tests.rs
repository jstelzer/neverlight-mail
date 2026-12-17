use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use serde_json::json;

use super::*;
use crate::engine::capabilities::CapabilityAccounts;
use crate::engine::session::JmapSession;
use crate::fake_jmap::{FakeJmap, Fault};

/// A client for `fake` whose session lists contacts in `books`, fetching at
/// most `per_get` cards a request.
fn offering(fake: &FakeJmap, books: &[&str], per_get: u32) -> JmapClient {
    let session = JmapSession {
        max_objects_in_get: per_get,
        capability_accounts: CapabilityAccounts {
            contacts: books.iter().map(|b| (*b).to_owned()).collect(),
            ..CapabilityAccounts::default()
        },
        ..JmapSession::for_test(fake.base())
    };
    crate::test_http::client(fake.base(), session)
}

/// A server's address book accounts: each one's cards and state, and what
/// changed at each state, for `/changes`.
#[derive(Default)]
struct Server {
    books: BTreeMap<String, Book>,
}

#[derive(Default, Clone)]
struct Book {
    cards: BTreeMap<String, Value>,
    state: u32,
    /// (state it led to, created/updated, destroyed)
    log: Vec<(u32, Vec<String>, Vec<String>)>,
    last_query: Vec<String>,
}

impl Book {
    fn put(&mut self, card: Value) {
        let id = card["id"].as_str().expect("id").to_owned();
        self.state += 1;
        self.cards.insert(id.clone(), card);
        self.log.push((self.state, vec![id], Vec::new()));
    }

    fn destroy(&mut self, id: &str) {
        self.state += 1;
        self.cards.remove(id);
        self.log.push((self.state, Vec::new(), vec![id.to_owned()]));
    }
}

fn card(id: &str, full: &str, emails: &[&str]) -> Value {
    let emails: serde_json::Map<String, Value> = emails
        .iter()
        .enumerate()
        .map(|(i, e)| (format!("e{i}"), json!({ "address": e })))
        .collect();
    json!({ "id": id, "name": { "full": full }, "emails": emails, "phones": { "p": {} } })
}

/// Answer the ContactCard methods from `server`. `/changes` gives one
/// state's changes at a time, so more than one is `hasMoreChanges`.
fn serve(fake: &FakeJmap, server: &Arc<Mutex<Server>>) {
    let s = server.clone();
    fake.on("ContactCard/query", move |args| {
        let mut server = s.lock().unwrap();
        let book = server
            .books
            .get_mut(args["accountId"].as_str().unwrap())
            .unwrap();
        let position = args["position"].as_u64().unwrap() as usize;
        let limit = args["limit"].as_u64().unwrap() as usize;
        let ids: Vec<String> = book
            .cards
            .keys()
            .skip(position)
            .take(limit)
            .cloned()
            .collect();
        book.last_query = ids.clone();
        json!({ "ids": ids, "position": position, "total": book.cards.len(),
                "queryState": book.state.to_string() })
    });
    let s = server.clone();
    fake.on("ContactCard/get", move |args| {
        let server = s.lock().unwrap();
        let book = &server.books[args["accountId"].as_str().unwrap()];
        assert_eq!(args["properties"], json!(PROPERTIES), "only what's kept");
        let ids: Vec<String> = match args.get("#ids") {
            Some(_) => book.last_query.clone(),
            None => serde_json::from_value(args["ids"].clone()).unwrap(),
        };
        let list: Vec<&Value> = ids.iter().filter_map(|id| book.cards.get(id)).collect();
        json!({ "list": list, "state": book.state.to_string(), "notFound": [] })
    });
    let s = server.clone();
    fake.on("ContactCard/changes", move |args| {
        let server = s.lock().unwrap();
        let book = &server.books[args["accountId"].as_str().unwrap()];
        let since: u32 = args["sinceState"].as_str().unwrap().parse().unwrap();
        let Some((to, changed, destroyed)) = book.log.iter().find(|(to, _, _)| *to == since + 1)
        else {
            return json!({ "oldState": since.to_string(), "newState": since.to_string(),
                           "hasMoreChanges": false, "created": [], "updated": [], "destroyed": [] });
        };
        json!({
            "oldState": since.to_string(),
            "newState": to.to_string(),
            "hasMoreChanges": *to < book.state,
            "created": [],
            "updated": changed,
            "destroyed": destroyed,
        })
    });
}

fn emails(found: &[Contact]) -> Vec<&str> {
    found.iter().map(|c| c.email.as_str()).collect()
}

async fn suggest(cache: &CacheHandle, typed: &str) -> Vec<Contact> {
    cache
        .suggest_contacts("acct".into(), typed.into(), 10)
        .await
        .expect("suggest")
}

#[tokio::test]
async fn without_the_capability_nothing_is_sent() {
    let fake = FakeJmap::start().await;
    let cache = CacheHandle::open_in_memory().expect("cache");
    let client = offering(&fake, &[], 500);
    assert_eq!(
        sync(&client, &cache, "acct").await.expect("sync"),
        ContactsSync::NotOffered
    );
    assert!(fake.methods().is_empty());
}

#[tokio::test]
async fn the_first_sync_fetches_every_card_a_page_at_a_time() {
    let fake = FakeJmap::start().await;
    let server = Arc::new(Mutex::new(Server::default()));
    {
        let mut s = server.lock().unwrap();
        let book = s.books.entry("me".into()).or_default();
        book.put(card("1", "Ada Lovelace", &["ada@example.com"]));
        book.put(card(
            "2",
            "Grace Hopper",
            &["grace@navy.example", "gh@example.org"],
        ));
        book.put(card("3", "Phone Only", &[]));
        book.put(card("4", "Émile Zola", &["emile@example.fr"]));
        book.put(card("5", "", &["noname@example.com"]));
    }
    serve(&fake, &server);
    let cache = CacheHandle::open_in_memory().expect("cache");
    let client = offering(&fake, &["me"], 2);

    let done = sync(&client, &cache, "acct").await.expect("sync");
    assert_eq!(
        done,
        ContactsSync::Synced {
            books: 1,
            changed: 5
        }
    );
    // Pages of two: 2 + 2 + 1, the total says when to stop.
    assert_eq!(fake.args("ContactCard/query").len(), 3);
    assert!(fake.args("ContactCard/changes").is_empty());

    assert_eq!(emails(&suggest(&cache, "ada").await), ["ada@example.com"]);
    // A surname, by its word; and either of a card's addresses.
    assert_eq!(
        emails(&suggest(&cache, "hop").await),
        ["grace@navy.example", "gh@example.org"]
    );
    assert_eq!(emails(&suggest(&cache, "GH@").await), ["gh@example.org"]);
    // Unicode case.
    assert_eq!(
        emails(&suggest(&cache, "émile").await),
        ["emile@example.fr"]
    );
    assert_eq!(
        emails(&suggest(&cache, "noname").await),
        ["noname@example.com"]
    );
    // Not inside a word.
    assert!(suggest(&cache, "velace").await.is_empty());
}

#[tokio::test]
async fn later_syncs_apply_the_changes() {
    let fake = FakeJmap::start().await;
    let server = Arc::new(Mutex::new(Server::default()));
    server
        .lock()
        .unwrap()
        .books
        .entry("me".into())
        .or_default()
        .put(card("1", "Ada Lovelace", &["ada@example.com"]));
    serve(&fake, &server);
    let cache = CacheHandle::open_in_memory().expect("cache");
    let client = offering(&fake, &["me"], 500);
    sync(&client, &cache, "acct").await.expect("first");

    {
        let mut s = server.lock().unwrap();
        let book = s.books.get_mut("me").unwrap();
        book.put(card("1", "Ada King", &["ada@king.example"]));
        book.put(card("2", "Grace Hopper", &["grace@navy.example"]));
        book.put(card("3", "Alan Turing", &["alan@example.com"]));
        book.destroy("3");
    }
    let done = sync(&client, &cache, "acct").await.expect("changes");
    // One state at a time: four pages of changes.
    assert_eq!(fake.args("ContactCard/changes").len(), 4);
    // Alan was gone before his card was fetched: two updates, one removal.
    assert_eq!(
        done,
        ContactsSync::Synced {
            books: 1,
            changed: 3
        }
    );

    let ada = suggest(&cache, "ada").await;
    assert_eq!(emails(&ada), ["ada@king.example"]);
    assert_eq!(ada[0].name, "Ada King");
    assert_eq!(
        emails(&suggest(&cache, "grace").await),
        ["grace@navy.example"]
    );
    assert!(suggest(&cache, "alan").await.is_empty());
    assert!(suggest(&cache, "lovelace").await.is_empty());
}

#[tokio::test]
async fn a_state_the_server_cant_follow_fetches_it_all_again() {
    let fake = FakeJmap::start().await;
    let server = Arc::new(Mutex::new(Server::default()));
    server
        .lock()
        .unwrap()
        .books
        .entry("me".into())
        .or_default()
        .put(card("1", "Ada Lovelace", &["ada@example.com"]));
    serve(&fake, &server);
    let cache = CacheHandle::open_in_memory().expect("cache");
    let client = offering(&fake, &["me"], 500);
    sync(&client, &cache, "acct").await.expect("first");

    // The server forgot its history: ada is gone, grace is new.
    {
        let mut s = server.lock().unwrap();
        let book = s.books.get_mut("me").unwrap();
        book.cards.clear();
        book.put(card("2", "Grace Hopper", &["grace@navy.example"]));
    }
    fake.fail(
        "ContactCard/changes",
        Fault::Method("cannotCalculateChanges"),
    );
    sync(&client, &cache, "acct").await.expect("refetch");
    assert_eq!(fake.args("ContactCard/query").len(), 2);
    assert!(suggest(&cache, "ada").await.is_empty());
    assert_eq!(
        emails(&suggest(&cache, "grace").await),
        ["grace@navy.example"]
    );
}

#[tokio::test]
async fn another_failure_keeps_the_cached_contacts() {
    let fake = FakeJmap::start().await;
    let server = Arc::new(Mutex::new(Server::default()));
    server
        .lock()
        .unwrap()
        .books
        .entry("me".into())
        .or_default()
        .put(card("1", "Ada Lovelace", &["ada@example.com"]));
    serve(&fake, &server);
    let cache = CacheHandle::open_in_memory().expect("cache");
    let client = offering(&fake, &["me"], 500);
    sync(&client, &cache, "acct").await.expect("first");

    fake.fail("ContactCard/changes", Fault::Method("serverFail"));
    assert!(sync(&client, &cache, "acct").await.is_err());
    assert_eq!(emails(&suggest(&cache, "ada").await), ["ada@example.com"]);
}

#[tokio::test]
async fn every_book_is_synced_and_one_no_longer_listed_is_dropped() {
    let fake = FakeJmap::start().await;
    let server = Arc::new(Mutex::new(Server::default()));
    {
        let mut s = server.lock().unwrap();
        s.books.entry("me".into()).or_default().put(card(
            "1",
            "Ada Lovelace",
            &["ada@example.com"],
        ));
        s.books
            .entry("org".into())
            .or_default()
            .put(card("1", "Kat Shared", &["kat@example.com"]));
    }
    serve(&fake, &server);
    let cache = CacheHandle::open_in_memory().expect("cache");
    let done = sync(&offering(&fake, &["me", "org"], 500), &cache, "acct")
        .await
        .expect("both");
    // The same card id in two accounts is two cards.
    assert_eq!(
        done,
        ContactsSync::Synced {
            books: 2,
            changed: 2
        }
    );
    assert_eq!(emails(&suggest(&cache, "kat").await), ["kat@example.com"]);
    assert_eq!(emails(&suggest(&cache, "ada").await), ["ada@example.com"]);

    // The shared book is gone from the session.
    sync(&offering(&fake, &["me"], 500), &cache, "acct")
        .await
        .expect("one");
    assert!(suggest(&cache, "kat").await.is_empty());
    assert_eq!(emails(&suggest(&cache, "ada").await), ["ada@example.com"]);

    // A sign-in without contacts: nothing kept.
    sync(&offering(&fake, &[], 500), &cache, "acct")
        .await
        .expect("none");
    assert!(suggest(&cache, "ada").await.is_empty());
}

#[test]
fn a_name_is_full_else_its_components() {
    let name = |v: Value| display_name(&v);
    assert_eq!(name(json!({ "full": " Ada Lovelace " })), "Ada Lovelace");
    // Fastmail's: components only, surname first.
    assert_eq!(
        name(json!({ "components": [
            { "kind": "surname", "value": "Stelzer" },
            { "kind": "given", "value": "Kathryn" },
        ]})),
        "Kathryn Stelzer"
    );
    assert_eq!(
        name(json!({ "full": "", "components": [
            { "kind": "title", "value": "Dr." },
            { "kind": "generation", "value": "Jr." },
            { "kind": "surname", "value": "King" },
            { "kind": "given", "value": "Martin" },
            { "kind": "given2", "value": "Luther" },
        ]})),
        "Martin Luther King Jr."
    );
    // Ordered: as given, with its separators.
    assert_eq!(
        name(
            json!({ "isOrdered": true, "defaultSeparator": " ", "components": [
                { "kind": "surname", "value": "Mao" },
                { "kind": "given", "value": "Zedong" },
            ]})
        ),
        "Mao Zedong"
    );
    assert_eq!(
        name(json!({ "isOrdered": true, "components": [
            { "kind": "surname", "value": "Lovelace" },
            { "kind": "separator", "value": ", " },
            { "kind": "given", "value": "Ada" },
        ]})),
        "Lovelace, Ada"
    );
    assert_eq!(name(json!({})), "");
}

#[test]
fn addresses_come_most_preferred_first_once_each() {
    let parsed = parse_card(&json!({
        "id": "c",
        "emails": {
            "b": { "address": "home@example.com" },
            "a": { "address": "work@example.com", "pref": 2 },
            "c": { "address": "main@example.com", "pref": 1 },
            "d": { "address": "MAIN@example.com" },
            "e": { "address": "  " },
            "f": { "label": "no address" },
        }
    }))
    .expect("card");
    assert_eq!(
        parsed.emails,
        ["main@example.com", "work@example.com", "home@example.com"]
    );
    assert_eq!(parsed.name, "");
    assert_eq!(parse_card(&json!({ "name": { "full": "No id" } })), None);
}

#[test]
fn choosing_a_contact_fills_in_its_name_and_address() {
    let contact = |name: &str| Contact {
        name: name.into(),
        email: "ada@example.com".into(),
    };
    assert_eq!(
        contact("Ada Lovelace").recipient(),
        "Ada Lovelace <ada@example.com>"
    );
    assert_eq!(
        contact("Lovelace, Ada").recipient(),
        "\"Lovelace, Ada\" <ada@example.com>"
    );
    assert_eq!(contact("").recipient(), "ada@example.com");
}

#[test]
fn the_entry_being_typed_is_after_the_last_separator() {
    assert_eq!(typing(""), "");
    assert_eq!(typing("ad"), "ad");
    assert_eq!(typing("grace@navy.example, Ad"), "Ad");
    assert_eq!(typing("a@example.com; "), "");
    // A comma inside a quoted name or an address doesn't separate.
    assert_eq!(typing("\"Lovelace, Ada"), "\"Lovelace, Ada");
    assert_eq!(typing("\"Lovelace, Ada\" <ada@example.com>, gr"), "gr");
}

#[test]
fn completing_replaces_the_entry_being_typed() {
    let ada = Contact {
        name: "Lovelace, Ada".into(),
        email: "ada@example.com".into(),
    };
    assert_eq!(
        complete("lov", &ada),
        "\"Lovelace, Ada\" <ada@example.com>, "
    );
    assert_eq!(
        complete("grace@navy.example,ad", &ada),
        "grace@navy.example, \"Lovelace, Ada\" <ada@example.com>, "
    );
    assert_eq!(
        complete("g@x.example; Lov", &ada),
        "g@x.example; \"Lovelace, Ada\" <ada@example.com>, "
    );
}

#[test]
fn a_contact_matches_by_address_or_a_word_of_its_name() {
    let ada = Contact {
        name: "Ada Lovelace".into(),
        email: "countess@example.org".into(),
    };
    for yes in ["", " ", "ada", "LOVE", "count", " Countess@ "] {
        assert!(matches(&ada, yes), "{yes:?}");
    }
    for no in ["velace", "example", "ada lovelace x"] {
        assert!(!matches(&ada, no), "{no:?}");
    }
    let emile = Contact {
        name: "Émile Zola".into(),
        email: "ez@example.fr".into(),
    };
    assert!(matches(&emile, "émi"));
}

#[tokio::test]
async fn contacts_are_offered_where_an_account_lists_them() {
    let fake = FakeJmap::start().await;
    assert!(offered(&offering(&fake, &["me"], 500)));
    assert!(!offered(&offering(&fake, &[], 500)));
}

#[path = "contacts_race_tests.rs"]
mod race;
