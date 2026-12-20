use super::*;
use crate::bridge::fixtures::{ffi_fixture_original, ffi_fixture_original_from_shop};

fn shop(level: FfiTrustLevel) -> String {
    ffi_trust_set(String::new(), "News@Shop.Example".into(), level)
}

#[test]
fn a_list_is_set_read_and_cleared_through_core() {
    let list = shop(FfiTrustLevel::OriginalAndRemote);
    assert!(matches!(
        ffi_trust_level(list.clone(), "Shop <news@shop.example>".into()),
        FfiTrustLevel::OriginalAndRemote
    ));
    assert!(matches!(
        ffi_trust_level(list.clone(), "other@shop.example".into()),
        FfiTrustLevel::NotTrusted
    ));
    assert_eq!(ffi_trust_addresses(list.clone()), ["news@shop.example"]);
    let cleared = ffi_trust_set(list, "news@shop.example".into(), FfiTrustLevel::NotTrusted);
    assert!(ffi_trust_addresses(cleared).is_empty());
    assert!(ffi_trust_addresses("garbled".into()).is_empty());
}

#[test]
fn the_sender_is_one_address_or_none() {
    assert_eq!(
        ffi_sender_of("Shop <News@Shop.Example>".into()).as_deref(),
        Some("news@shop.example")
    );
    assert_eq!(ffi_sender_of("a@x.test, b@x.test".into()), None);
}

#[test]
fn an_original_is_decided_against_the_list() {
    let from_shop = ffi_fixture_original_from_shop();
    assert!(matches!(
        from_shop.trust_decision(shop(FfiTrustLevel::Original)),
        FfiTrustDecision::ShowOriginal
    ));
    assert!(matches!(
        from_shop.trust_decision(shop(FfiTrustLevel::OriginalAndRemote)),
        FfiTrustDecision::ShowWithRemote
    ));
    assert!(matches!(
        from_shop.trust_decision(String::new()),
        FfiTrustDecision::NotTrusted
    ));
    // The other fixture has no sender check, and no From.
    let unchecked = ffi_fixture_original();
    assert!(matches!(
        unchecked.trust_decision(shop(FfiTrustLevel::Original)),
        FfiTrustDecision::NotTrusted
    ));
}
