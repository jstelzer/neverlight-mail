use super::*;

fn ada() -> FfiContact {
    FfiContact {
        name: "Lovelace, Ada".into(),
        email: "ada@example.com".into(),
    }
}

#[test]
fn the_entry_being_typed_is_filled_in_as_core_does() {
    assert_eq!(ffi_contact_typing("bob@example.com, lov".into()), "lov");
    assert_eq!(
        ffi_contact_complete("bob@example.com, lov".into(), ada()),
        "bob@example.com, \"Lovelace, Ada\" <ada@example.com>, "
    );
    assert_eq!(
        ffi_contact_recipient(ada()),
        "\"Lovelace, Ada\" <ada@example.com>"
    );
}

#[test]
fn matching_is_cores() {
    assert!(ffi_contact_matches(ada(), "ada".into()));
    assert!(ffi_contact_matches(ada(), "".into()));
    assert!(!ffi_contact_matches(ada(), "example".into()));
}

#[test]
fn the_list_hands_out_each_contact() {
    let list = super::super::ffi_fixture_contacts();
    assert_eq!(list.contact_count(), 3);
    assert!(list.contact_at(3).is_none());
    let first = list.contact_at(0).expect("first");
    assert_eq!(first.email, "ada@example.com");
}
