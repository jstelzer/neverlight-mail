//! Contacts' bridge (#179): sync an account's address books, look up what's
//! typed in To or Cc, list the whole book, and core's rules for the entry
//! being typed, filling one in, and filtering. Bridge code lives in
//! `bridge/contacts.rs`.

use super::super::*;
use super::ffi::FfiError;

#[swift_bridge::bridge]
mod ffi_contacts {
    enum FfiContactsSync {
        /// No account in the session offers contacts: nothing was sent, and
        /// what was kept for the account is gone.
        NotOffered,
        Synced,
    }

    // A suggested recipient: one of a card's addresses, with its name
    // (empty if it has none).
    #[swift_bridge(swift_repr = "struct")]
    struct FfiContact {
        name: String,
        email: String,
    }

    #[swift_bridge(already_declared)]
    enum FfiError {}

    extern "Rust" {
        #[swift_bridge(already_declared)]
        type FfiJmapSession;

        // Whether any account in the session lists contacts; nothing is sent.
        fn contacts_offered(self: &FfiJmapSession) -> bool;
        // Bring the cached contacts up to date with the server.
        async fn sync_contacts(self: &FfiJmapSession) -> Result<FfiContactsSync, FfiError>;
        // Up to six contacts for what's being typed (see ffi_contact_typing):
        // an address, or a word of the name, starting with it.
        async fn suggest_contacts(
            self: &FfiJmapSession,
            typed: String,
        ) -> Result<FfiContactList, FfiError>;
        // Every contact, named first, one per address.
        async fn contacts(self: &FfiJmapSession) -> Result<FfiContactList, FfiError>;
    }

    extern "Rust" {
        type FfiContactList;

        fn contact_count(&self) -> usize;
        fn contact_at(&self, index: usize) -> Option<FfiContact>;
    }

    extern "Rust" {
        // What's being typed in a recipient field: the entry after the
        // last separator, trimmed.
        fn ffi_contact_typing(field: String) -> String;
        // The field with that entry replaced by the contact, and ", ".
        fn ffi_contact_complete(field: String, contact: FfiContact) -> String;
        // `Name <address>`, quoted where it must be, or the bare address.
        fn ffi_contact_recipient(contact: FfiContact) -> String;
        // Whether the contact is one `typed` asks for; blank matches all.
        fn ffi_contact_matches(contact: FfiContact, typed: String) -> bool;
        // For the Swift boundary tests (fixtures.rs, #33).
        fn ffi_fixture_contacts() -> FfiContactList;
    }
}

pub(in crate::bridge) use ffi_contacts::{FfiContact, FfiContactsSync};
