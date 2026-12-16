//! Masked Email's bridge (#177): whether the account offers it, its list
//! (the cache's, then the server's), a state change, a new address, an edit
//! of an address's site and note (#250), and a
//! message's recipients to match against the list. Bridge code lives in
//! `bridge/masked_email.rs`.

use super::super::*;
use super::ffi::FfiError;

#[swift_bridge::bridge]
mod ffi_masked_email {
    enum FfiMaskedState {
        /// Made, no mail yet: deleted in a day unless mail arrives.
        Pending,
        Enabled,
        /// Its mail goes to Trash.
        Disabled,
        /// Its mail bounces.
        Deleted,
    }

    enum FfiMaskedAccess {
        Offered,
        /// A browser sign-in from before the app asked for Masked Email
        /// (#176): a new sign-in may get it.
        SignInAgain,
        NotOffered,
    }

    // One masked address. `site`: the site it was made for, else its note;
    // None for neither.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiMaskedEmail {
        id: String,
        email: String,
        state: FfiMaskedState,
        site: Option<String>,
        description: String,
        // The site as an edit form shows it: example.com, or the whole
        // origin when it isn't https://; empty for none (#250).
        typed_site: String,
    }

    // What an address is for after an edit (#250): `site`, `typed_site`
    // and `description` as FfiMaskedEmail has them.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiMaskedPurpose {
        site: Option<String>,
        typed_site: String,
        description: String,
    }

    #[swift_bridge(already_declared)]
    enum FfiError {}

    extern "Rust" {
        #[swift_bridge(already_declared)]
        type FfiJmapSession;

        // Decided when the account connected; nothing is sent.
        fn masked_email_access(self: &FfiJmapSession) -> FfiMaskedAccess;
        // The cached list (empty without the cache or one).
        async fn cached_masked_emails(self: &FfiJmapSession) -> Result<FfiMaskedList, FfiError>;
        // The server's list, cached; empty where not offered.
        async fn masked_emails(self: &FfiJmapSession) -> Result<FfiMaskedList, FfiError>;
        // Returns the state the server took. (Not Result<(), FfiError>: mod.rs
        // declares that one, and a second makes the C header define it twice.)
        async fn set_masked_state(
            self: &FfiJmapSession,
            id: String,
            state: FfiMaskedState,
        ) -> Result<FfiMaskedState, FfiError>;
        // A new address, enabled, for a site as typed (example.com or a
        // URL; its origin is kept) with a note; either may be blank, not
        // both. Failed naming what isn't a site.
        async fn create_masked_email(
            self: &FfiJmapSession,
            site: String,
            note: String,
        ) -> Result<FfiMaskedEmail, FfiError>;
        // Change an address's site and note, as typed (the same rules as a
        // new one); what it's for now. Failed naming what isn't a site.
        async fn edit_masked_email(
            self: &FfiJmapSession,
            id: String,
            site: String,
            note: String,
        ) -> Result<FfiMaskedPurpose, FfiError>;
    }

    extern "Rust" {
        type FfiMaskedList;

        fn masked_count(&self) -> usize;
        fn masked_at(&self, index: usize) -> Option<FfiMaskedEmail>;
    }

    extern "Rust" {
        // A message's recipients (To, then Cc, as the message holds them):
        // the addresses to compare, ignoring case, with the list's.
        fn ffi_recipients(to: String, cc: String) -> Vec<String>;
        // For the Swift boundary tests (fixtures.rs, #33).
        fn ffi_fixture_masked_emails() -> FfiMaskedList;
        fn ffi_fixture_masked_purpose() -> FfiMaskedPurpose;
    }
}

pub(in crate::bridge) use ffi_masked_email::{
    FfiMaskedAccess, FfiMaskedEmail, FfiMaskedPurpose, FfiMaskedState,
};
