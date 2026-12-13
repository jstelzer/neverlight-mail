use super::*;
use crate::bridge::fixtures::ffi_fixture_masked_emails;

#[test]
fn each_address_crosses_with_its_state_and_what_to_call_it() {
    let list = ffi_fixture_masked_emails();
    assert_eq!(list.masked_count(), 4);
    let at = |i| list.masked_at(i).expect("in range");

    let shop = at(0);
    assert_eq!(
        (shop.id.as_str(), shop.email.as_str()),
        ("shop", "shop@fastmail.example")
    );
    assert!(matches!(shop.state, FfiMaskedState::Enabled));
    assert_eq!(shop.site.as_deref(), Some("shop.example"));

    // No site: its note names it.
    let note = at(1);
    assert!(matches!(note.state, FfiMaskedState::Disabled));
    assert_eq!(note.site.as_deref(), Some(note.description.as_str()));

    let bare = at(2);
    assert!(matches!(bare.state, FfiMaskedState::Deleted));
    assert_eq!(bare.site, None);

    assert!(matches!(at(3).state, FfiMaskedState::Pending));
    assert!(list.masked_at(4).is_none());
}

#[test]
fn states_go_both_ways() {
    for state in [
        MaskedState::Pending,
        MaskedState::Enabled,
        MaskedState::Disabled,
        MaskedState::Deleted,
    ] {
        assert_eq!(core_state(ffi_state(state)), state);
    }
}

#[test]
fn recipients_are_core_s() {
    assert_eq!(
        ffi_recipients("Shop <a@x.example>".into(), "b@x.example".into()),
        ["a@x.example", "b@x.example"]
    );
}
