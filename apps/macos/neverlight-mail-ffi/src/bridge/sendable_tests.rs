//! Swift treats these Rust types as safe to use from any thread
//! (`BridgeSendable.swift`, `@unchecked Sendable`): Swift checks nothing,
//! so each must be `Send + Sync` here (#283). The list is checked against
//! that file: an opaque type marked there and not asserted here fails.

use std::collections::BTreeSet;

fn sendable<T: Send + Sync>() {}

/// Every opaque type Swift marks `@unchecked Sendable`, asserted.
const ASSERTED: &[&str] = &[
    "FfiJmapSession",
    "FfiPushWaiter",
    "FfiFolderList",
    "FfiMessageList",
    "FfiThreadList",
    "FfiBodyResult",
    "FfiResumedDraft",
    "FfiOutboxList",
    "FfiSenders",
    "FfiVacation",
    "FfiMaskedList",
    "FfiContactList",
    "FfiSubscriptionList",
    "FfiOriginal",
    "FfiVerifiedAccount",
    "FfiVerifiedReauth",
    "FfiSearch",
];

#[test]
fn every_type_swift_shares_across_threads_is_send_and_sync() {
    sendable::<super::FfiJmapSession>();
    sendable::<super::FfiPushWaiter>();
    sendable::<super::FfiFolderList>();
    sendable::<super::FfiMessageList>();
    sendable::<super::FfiThreadList>();
    sendable::<super::FfiBodyResult>();
    sendable::<super::FfiResumedDraft>();
    sendable::<super::FfiOutboxList>();
    sendable::<super::FfiSenders>();
    sendable::<super::FfiVacation>();
    sendable::<super::FfiMaskedList>();
    sendable::<super::FfiContactList>();
    sendable::<super::FfiSubscriptionList>();
    sendable::<super::FfiOriginal>();
    sendable::<super::FfiVerifiedAccount>();
    sendable::<super::FfiVerifiedReauth>();
    sendable::<super::FfiSearch>();
}

#[test]
fn the_list_covers_every_opaque_type_swift_marks_sendable() {
    let swift = include_str!("../../../NeverlightMail/NeverlightMail/BridgeSendable.swift");
    let marked: BTreeSet<&str> = swift
        .lines()
        .filter_map(|line| line.strip_prefix("extension "))
        .filter_map(|rest| rest.strip_suffix(": @unchecked Sendable {}"))
        .collect();
    let declarations = [
        include_str!("declarations/mod.rs"),
        include_str!("declarations/contacts.rs"),
        include_str!("declarations/masked_email.rs"),
        include_str!("declarations/original.rs"),
        include_str!("declarations/outbox.rs"),
        include_str!("declarations/policy.rs"),
        include_str!("declarations/push.rs"),
        include_str!("declarations/push_subscription.rs"),
        include_str!("declarations/search.rs"),
        include_str!("declarations/setup.rs"),
        include_str!("declarations/vacation.rs"),
    ];
    let opaque: BTreeSet<&str> = declarations
        .iter()
        .flat_map(|file| file.lines())
        .filter_map(|line| line.trim().strip_prefix("type "))
        .filter_map(|rest| rest.strip_suffix(';'))
        .collect();
    let asserted: BTreeSet<&str> = ASSERTED.iter().copied().collect();
    let missing: Vec<&&str> = marked
        .intersection(&opaque)
        .filter(|name| !asserted.contains(*name))
        .collect();
    assert!(
        missing.is_empty(),
        "marked @unchecked Sendable in Swift, not asserted Send + Sync here: {missing:?}"
    );
    assert!(
        marked.len() > ASSERTED.len(),
        "read nothing from BridgeSendable.swift"
    );
}
