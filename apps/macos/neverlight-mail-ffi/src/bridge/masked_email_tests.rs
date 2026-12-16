use super::*;
use crate::bridge::fixtures::{ffi_fixture_masked_emails, ffi_fixture_masked_purpose};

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

#[test]
fn an_address_and_an_edit_cross_with_the_site_to_edit() {
    let list = ffi_fixture_masked_emails();
    let at = |i| list.masked_at(i).expect("in range");
    assert_eq!(at(0).typed_site, "shop.example");
    assert_eq!(at(1).typed_site, "");

    let purpose = ffi_fixture_masked_purpose();
    assert_eq!(purpose.site.as_deref(), Some("intranet.example:8080"));
    assert_eq!(purpose.typed_site, "http://intranet.example:8080");
    assert!(!purpose.description.is_empty());
}

fn address(id: &str, state: MaskedState) -> MaskedEmail {
    MaskedEmail {
        id: id.into(),
        email: format!("{id}@fm.com"),
        state,
        for_domain: None,
        description: String::new(),
        created_by: String::new(),
        created_at: None,
        last_message_at: None,
    }
}

/// #256: a read sent before a change, saved after it, mustn't undo it in
/// the cache.
#[tokio::test]
async fn a_read_sent_before_a_change_doesnt_undo_it_in_the_cache() {
    let cache = CacheHandle::open_in_memory().expect("cache");
    let kept = MaskedCache::default();
    let before = vec![address("off", MaskedState::Disabled)];
    kept.save_read(&cache, "a", kept.reading().await, before.clone())
        .await;

    let read = kept.reading().await; // a refresh's read goes out
    kept.change(&cache, "a", |list| list[0].state = MaskedState::Enabled)
        .await;
    kept.save_read(&cache, "a", read, before).await; // and lands after

    let cached = cache.masked_emails("a".into()).await.expect("read");
    assert_eq!(
        cached[0].state,
        MaskedState::Enabled,
        "the change was undone"
    );

    // A read sent after the change is saved.
    let newer = vec![address("new", MaskedState::Enabled)];
    kept.save_read(&cache, "a", kept.reading().await, newer)
        .await;
    let cached = cache.masked_emails("a".into()).await.expect("read");
    assert_eq!(cached[0].id, "new");
}
