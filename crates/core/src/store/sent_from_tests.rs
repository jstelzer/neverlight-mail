use super::*;
use crate::engine::store::folder_queries::do_remove_account;
use crate::engine::store::schema::migrated_in_memory;

#[test]
fn most_recent_first_one_row_per_address_in_any_case() {
    let conn = migrated_in_memory();
    do_record(&conn, "a", "shaitan@neverlight.com", 10).unwrap();
    do_record(&conn, "a", "mental@neverlight.com", 20).unwrap();
    do_record(&conn, "a", "jason@neverlight.com", 30).unwrap();
    do_record(&conn, "a", "Mental@Neverlight.com", 40).unwrap();

    assert_eq!(
        do_list(&conn, "a").unwrap(),
        [
            "Mental@Neverlight.com",
            "jason@neverlight.com",
            "shaitan@neverlight.com"
        ]
    );
}

#[test]
fn a_send_in_the_same_millisecond_still_counts_as_the_latest() {
    let conn = migrated_in_memory();
    do_record(&conn, "a", "mental@neverlight.com", 10).unwrap();
    do_record(&conn, "a", "jason@neverlight.com", 10).unwrap();
    do_record(&conn, "a", "mental@neverlight.com", 10).unwrap();
    assert_eq!(do_list(&conn, "a").unwrap()[0], "mental@neverlight.com");
}

#[test]
fn accounts_are_separate_and_removing_one_forgets_its_addresses() {
    let conn = migrated_in_memory();
    do_record(&conn, "a", "mental@neverlight.com", 10).unwrap();
    do_record(&conn, "b", "bob@example.com", 10).unwrap();
    do_record(&conn, "a", "  ", 20).unwrap();
    assert_eq!(do_list(&conn, "a").unwrap(), ["mental@neverlight.com"]);

    do_remove_account(&conn, "a").unwrap();
    assert!(do_list(&conn, "a").unwrap().is_empty());
    assert_eq!(do_list(&conn, "b").unwrap(), ["bob@example.com"]);
}
