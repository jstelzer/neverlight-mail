//! A contact sync racing the server and another sync on the same cache
//! (#295, `tla/Contacts.tla`).

use super::*;

/// A server with one book, `me`, holding `cards` (id, name, address).
fn server_with(cards: &[(&str, &str, &str)]) -> Arc<Mutex<Server>> {
    let server = Arc::new(Mutex::new(Server::default()));
    {
        let mut s = server.lock().unwrap();
        let book = s.books.entry("me".into()).or_default();
        for (id, name, email) in cards {
            book.put(card(id, name, &[email]));
        }
    }
    server
}

fn book(server: &Arc<Mutex<Server>>) -> std::sync::MutexGuard<'_, Server> {
    server.lock().unwrap()
}

#[tokio::test]
async fn a_card_removed_during_the_first_fetch_doesnt_hide_another() {
    // Pages of two. After the first page, card 1 goes: every card after it
    // moves up one place, and the next page, from position 2, would start
    // at card 4. Card 3, unchanged, would be in no later /changes.
    let fake = FakeJmap::start().await;
    let server = server_with(&[
        ("1", "One", "one@example.com"),
        ("2", "Two", "two@example.com"),
        ("3", "Three", "three@example.com"),
        ("4", "Four", "four@example.com"),
        ("5", "Five", "five@example.com"),
    ]);
    serve(&fake, &server);
    let cache = CacheHandle::open_in_memory().expect("cache");
    let client = offering(&fake, &["me"], 2);

    let first = fake.hold("ContactCard/query");
    let syncing = tokio::spawn({
        let (client, cache) = (client.clone(), cache.clone());
        async move { sync(&client, &cache, "acct").await }
    });
    first.arrived().await;
    let second = fake.hold("ContactCard/query");
    first.release();
    second.arrived().await;
    book(&server).books.get_mut("me").unwrap().destroy("1");
    second.release();
    syncing.await.expect("task").expect("sync");
    sync(&client, &cache, "acct").await.expect("next sync");

    let all = cache.contacts("acct".into()).await.expect("contacts");
    let mut got = emails(&all);
    got.sort_unstable();
    assert_eq!(
        got,
        [
            "five@example.com",
            "four@example.com",
            "three@example.com",
            "two@example.com"
        ]
    );
}

#[tokio::test]
async fn an_older_save_doesnt_land_under_a_newer_state() {
    // Sync A's answer was made at state 2 (card x edited) and arrives late,
    // after sync B saved state 3 (x deleted) and sync C, from state 3, is
    // waiting on its /changes. A's save would put x back at state 2, and
    // C's would then set state 3 over it: x, deleted at 3, kept for good.
    let fake = FakeJmap::start().await;
    let server = server_with(&[("x", "Ex", "x@example.com")]);
    serve(&fake, &server);
    let cache = CacheHandle::open_in_memory().expect("cache");
    let client = offering(&fake, &["me"], 500);
    sync(&client, &cache, "acct").await.expect("first sync");

    book(&server)
        .books
        .get_mut("me")
        .unwrap()
        .put(card("x", "Ex Edited", &["x@example.com"]));
    let late = fake.hold("ContactCard/get");
    let a = tokio::spawn({
        let (client, cache) = (client.clone(), cache.clone());
        async move { sync(&client, &cache, "acct").await }
    });
    late.arrived().await;
    // What A's /get answers: the book as it is now, at state 2.
    let at_two = book(&server).books.clone();

    book(&server).books.get_mut("me").unwrap().destroy("x");
    sync(&client, &cache, "acct").await.expect("sync B");
    assert!(suggest(&cache, "x@").await.is_empty(), "B saw x deleted");

    let waiting = fake.hold("ContactCard/changes");
    let c = tokio::spawn({
        let (client, cache) = (client.clone(), cache.clone());
        async move { sync(&client, &cache, "acct").await }
    });
    waiting.arrived().await;

    let now = std::mem::replace(&mut book(&server).books, at_two);
    late.release();
    a.await.expect("task").expect("sync A");
    book(&server).books = now;
    waiting.release();
    c.await.expect("task").expect("sync C");

    assert!(
        suggest(&cache, "x@").await.is_empty(),
        "x, deleted, isn't suggested"
    );
}
