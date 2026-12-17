use super::*;
use crate::engine::contacts::Card;
use crate::engine::store::accounts::do_remove_account;
use crate::engine::store::schema::migrated_in_memory;
use crate::engine::store::state_base::StateBase;

fn card(id: &str, name: &str, emails: &[&str]) -> Card {
    Card {
        id: id.into(),
        name: name.into(),
        emails: emails.iter().map(|e| (*e).to_owned()).collect(),
    }
}

fn save(conn: &Connection, book: &str, replace: Replace, upsert: Vec<Card>, destroyed: &[&str]) {
    let changes = BookChanges {
        replace,
        upsert,
        destroyed: destroyed.iter().map(|d| (*d).to_owned()).collect(),
        state: "s".into(),
        base: StateBase(do_state(conn, "acct", book).expect("state")),
    };
    assert_eq!(
        do_save(conn, "acct", book, &changes).expect("save"),
        Saved::Written
    );
}

fn found(conn: &Connection, typed: &str) -> Vec<String> {
    do_suggest(conn, "acct", typed, 10)
        .expect("suggest")
        .into_iter()
        .map(|c| c.recipient())
        .collect()
}

#[test]
fn the_state_is_saved_with_the_cards() {
    let conn = migrated_in_memory();
    assert_eq!(do_state(&conn, "acct", "me").unwrap(), None);
    let changes = BookChanges {
        replace: Replace::All,
        upsert: vec![card("1", "Ada", &["ada@example.com"])],
        destroyed: Vec::new(),
        state: "42".into(),
        base: StateBase(None),
    };
    assert_eq!(
        do_save(&conn, "acct", "me", &changes).unwrap(),
        Saved::Written
    );
    assert_eq!(
        do_state(&conn, "acct", "me").unwrap().as_deref(),
        Some("42")
    );
    assert_eq!(do_state(&conn, "other", "me").unwrap(), None);

    // A save based on another state writes nothing (#295).
    let older = BookChanges {
        replace: Replace::All,
        upsert: Vec::new(),
        destroyed: Vec::new(),
        state: "41".into(),
        base: StateBase(Some("40".into())),
    };
    assert_eq!(do_save(&conn, "acct", "me", &older).unwrap(), Saved::Stale);
    assert_eq!(
        do_state(&conn, "acct", "me").unwrap().as_deref(),
        Some("42")
    );
    assert_eq!(found(&conn, "ada"), ["Ada <ada@example.com>"]);
}

#[test]
fn suggestions_match_an_address_or_a_word_of_the_name() {
    let conn = migrated_in_memory();
    save(
        &conn,
        "me",
        Replace::All,
        vec![
            card(
                "1",
                "Ada Lovelace",
                &["ada@example.com", "countess@example.org"],
            ),
            card("2", "Grace Hopper", &["grace@navy.example"]),
            card("3", "", &["adams@example.com"]),
            card("4", "Lovelace, Ada", &["ADA@example.com"]),
        ],
        &[],
    );
    // Named first, by name; the unnamed last; one per address, any case.
    assert_eq!(
        found(&conn, "ada"),
        [
            "Ada Lovelace <ada@example.com>",
            "Ada Lovelace <countess@example.org>",
            "adams@example.com",
        ]
    );
    assert_eq!(
        found(&conn, " Love"),
        [
            "Ada Lovelace <ada@example.com>",
            "Ada Lovelace <countess@example.org>",
        ]
    );
    assert_eq!(
        found(&conn, "countess"),
        ["Ada Lovelace <countess@example.org>"]
    );
    assert!(found(&conn, "").is_empty());
    assert!(found(&conn, "example").is_empty());
}

#[test]
fn like_wildcards_typed_are_literal() {
    let conn = migrated_in_memory();
    save(
        &conn,
        "me",
        Replace::All,
        vec![
            card("1", "Under_score", &["a_b@example.com"]),
            card("2", "Other", &["axb@example.com"]),
            card("3", "Pct", &["100%@example.com"]),
        ],
        &[],
    );
    assert_eq!(found(&conn, "a_"), ["Under_score <a_b@example.com>"]);
    assert!(found(&conn, "%").is_empty());
    assert_eq!(found(&conn, "100%"), ["Pct <100%@example.com>"]);
}

#[test]
fn the_limit_holds() {
    let conn = migrated_in_memory();
    let cards = (0..20)
        .map(|i| {
            card(
                &i.to_string(),
                &format!("Sam {i:02}"),
                &[&format!("sam{i}@example.com")],
            )
        })
        .collect();
    save(&conn, "me", Replace::All, cards, &[]);
    assert_eq!(do_suggest(&conn, "acct", "sam", 5).unwrap().len(), 5);
    assert!(do_suggest(&conn, "acct", "sam", 0).unwrap().is_empty());
}

#[test]
fn changes_replace_a_card_and_destroy_one_all_replaces_the_book() {
    let conn = migrated_in_memory();
    save(
        &conn,
        "me",
        Replace::All,
        vec![
            card("1", "Ada", &["ada@example.com", "ada2@example.com"]),
            card("2", "Grace", &["grace@example.com"]),
        ],
        &[],
    );
    save(
        &conn,
        "org",
        Replace::All,
        vec![card("1", "Kat", &["kat@example.com"])],
        &[],
    );

    // Card 1 in `me` loses an address; card 2 goes. `org`'s card 1 stays.
    save(
        &conn,
        "me",
        Replace::Changes,
        vec![card("1", "Ada", &["ada@example.com"])],
        &["2"],
    );
    assert_eq!(found(&conn, "ada"), ["Ada <ada@example.com>"]);
    assert!(found(&conn, "grace").is_empty());
    assert_eq!(found(&conn, "kat"), ["Kat <kat@example.com>"]);

    save(
        &conn,
        "me",
        Replace::All,
        vec![card("9", "Zed", &["zed@example.com"])],
        &[],
    );
    assert!(found(&conn, "ada").is_empty());
    assert_eq!(found(&conn, "zed"), ["Zed <zed@example.com>"]);
    assert_eq!(found(&conn, "kat"), ["Kat <kat@example.com>"]);
}

#[test]
fn keeping_books_forgets_the_rest() {
    let conn = migrated_in_memory();
    save(
        &conn,
        "me",
        Replace::All,
        vec![card("1", "Ada", &["ada@example.com"])],
        &[],
    );
    save(
        &conn,
        "org",
        Replace::All,
        vec![card("1", "Kat", &["kat@example.com"])],
        &[],
    );
    do_keep_books(&conn, "acct", &["me".to_owned()]).unwrap();
    assert!(found(&conn, "kat").is_empty());
    assert_eq!(do_state(&conn, "acct", "org").unwrap(), None);
    assert_eq!(found(&conn, "ada"), ["Ada <ada@example.com>"]);
    do_keep_books(&conn, "acct", &[]).unwrap();
    assert!(found(&conn, "ada").is_empty());
}

#[test]
fn removing_the_account_removes_its_contacts() {
    let conn = migrated_in_memory();
    save(
        &conn,
        "me",
        Replace::All,
        vec![card("1", "Ada", &["ada@example.com"])],
        &[],
    );
    do_remove_account(&conn, "acct").unwrap();
    assert!(found(&conn, "ada").is_empty());
    assert_eq!(do_state(&conn, "acct", "me").unwrap(), None);
}

#[test]
fn the_list_is_every_address_once_named_first() {
    let conn = migrated_in_memory();
    save(
        &conn,
        "me",
        Replace::All,
        vec![
            card("1", "Grace Hopper", &["grace@navy.example"]),
            card("2", "", &["nameless@example.com"]),
            card(
                "3",
                "Ada Lovelace",
                &["ada@example.com", "countess@example.org"],
            ),
        ],
        &[],
    );
    save(
        &conn,
        "org",
        Replace::All,
        vec![card("9", "Ada L.", &["ADA@example.com"])],
        &[],
    );
    let all: Vec<String> = do_list(&conn, "acct")
        .unwrap()
        .iter()
        .map(|c| c.recipient())
        .collect();
    assert_eq!(
        all,
        [
            "Ada L. <ADA@example.com>",
            "Ada Lovelace <countess@example.org>",
            "Grace Hopper <grace@navy.example>",
            "nameless@example.com",
        ]
    );
    assert!(do_list(&conn, "other").unwrap().is_empty());
}
