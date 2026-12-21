//! The original HTML's bridge (#35): a message's own HTML, prepared by core
//! for the locked-down view, and its inline parts. Fetched on demand, never
//! cached. Bridge code lives in `bridge/original.rs`.

use super::super::*;
use super::ffi::FfiError;

#[swift_bridge::bridge]
mod ffi_original {
    enum FfiOriginalKind {
        // The HTML, ready for the view, and its parts.
        Html,
        // The message has no HTML part.
        NoHtml,
        // The HTML can't be prepared (unshowable_reason); keep the safe view.
        Unshowable,
    }

    #[swift_bridge(already_declared)]
    enum FfiError {}

    extern "Rust" {
        #[swift_bridge(already_declared)]
        type FfiJmapSession;

        // The message's own HTML and the parts its cid: references name.
        async fn fetch_original(
            self: &FfiJmapSession,
            email_id: String,
        ) -> Result<FfiOriginal, FfiError>;
    }

    extern "Rust" {
        type FfiOriginal;

        fn kind(&self) -> FfiOriginalKind;
        // Empty unless kind is Html.
        fn html(&self) -> String;
        // Empty unless kind is Unshowable.
        fn unshowable_reason(&self) -> String;
        fn part_count(&self) -> usize;
        // Without angle brackets: what follows `cid:` in the HTML.
        fn part_content_id(&self, index: usize) -> String;
        fn part_mime_type(&self, index: usize) -> String;
        fn part_data(&self, index: usize) -> Vec<u8>;
    }

    extern "Rust" {
        // For the Swift boundary tests (fixtures.rs, #33): HTML with two
        // parts, and one of each other kind.
        fn ffi_fixture_original() -> FfiOriginal;
        fn ffi_fixture_original_no_html() -> FfiOriginal;
        fn ffi_fixture_original_unshowable() -> FfiOriginal;
        // From news@shop.example, DMARC passed for shop.example (#215).
        fn ffi_fixture_original_from_shop() -> FfiOriginal;
    }
}

pub(in crate::bridge) use ffi_original::FfiOriginalKind;
