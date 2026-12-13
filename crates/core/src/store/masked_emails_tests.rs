use super::*;
use crate::engine::store::folder_queries::do_remove_account;
use crate::engine::store::schema::migrated_in_memory;

fn masked(id: &str, email: &str) -> MaskedEmail {
    MaskedEmail {
        id: id.into(),
        email: email.into(),
        state: MaskedState::Enabled,
        for_domain: None,
        description: String::new(),
        created_by: String::new(),
        created_at: None,
        last_message_at: None,
    }
}

#[test]
fn a_saved_list_reads_back_whole() {
    let conn = migrated_in_memory();
    let full = MaskedEmail {
        state: MaskedState::Disabled,
        for_domain: Some("https://shop.example.com".into()),
        description: "Shop".into(),
        created_by: "1Password".into(),
        created_at: Some("2026-10-01T12:00:00Z".parse().unwrap()),
        last_message_at: Some("2026-12-01T08:30:00.5Z".parse().unwrap()),
        ..masked("1", "tidy.owl1234@fastmail.com")
    };
    do_save(
        &conn,
        "a",
        &[full.clone(), masked("2", "brave.fox5678@fastmail.com")],
    )
    .unwrap();
    let got = do_load(&conn, "a").unwrap();
    assert_eq!(got, [masked("2", "brave.fox5678@fastmail.com"), full]);
}

#[test]
fn a_save_replaces_the_accounts_list_and_no_other() {
    let conn = migrated_in_memory();
    do_save(
        &conn,
        "a",
        &[
            masked("1", "one@fastmail.com"),
            masked("2", "two@fastmail.com"),
        ],
    )
    .unwrap();
    do_save(&conn, "b", &[masked("1", "other@fastmail.com")]).unwrap();
    do_save(&conn, "a", &[masked("3", "three@fastmail.com")]).unwrap();
    assert_eq!(
        do_load(&conn, "a").unwrap(),
        [masked("3", "three@fastmail.com")]
    );
    assert_eq!(
        do_load(&conn, "b").unwrap(),
        [masked("1", "other@fastmail.com")]
    );
}

#[test]
fn removing_the_account_removes_its_list() {
    let conn = migrated_in_memory();
    do_save(&conn, "a", &[masked("1", "one@fastmail.com")]).unwrap();
    do_remove_account(&conn, "a").unwrap();
    assert!(do_load(&conn, "a").unwrap().is_empty());
}
