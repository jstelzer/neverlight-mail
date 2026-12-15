//! Search's bridge (#222): the cache's hits and each server's, merged by
//! core's `search::Results` on the Rust side; Swift starts a search, asks
//! each account's server, and reads the rows. Bridge code lives in
//! `bridge/search.rs`.

use super::super::*;
use super::ffi::FfiError;
use super::policy::FfiResponse;

#[swift_bridge::bridge]
mod ffi_search {
    enum FfiSearchOrder {
        Newest,
        Oldest,
        // Best match first: the cache ranks; the server's others follow,
        // newest first.
        Relevance,
    }

    // Where a row's thread was found.
    enum FfiFound {
        Cache,
        Server,
        Both,
    }

    // Where the servers' side of the search stands.
    enum FfiServerState {
        // None asked yet: the rows are the cache's.
        NotAsked,
        Asking,
        // Every server asked has answered or failed.
        Answered,
    }

    enum FfiSnippetKind {
        Text,
        // What matched.
        Match,
    }

    // A run of a snippet: plain text, never markup.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiSnippetPart {
        text: String,
        kind: FfiSnippetKind,
    }

    // A row besides its email: where it was found, and how many parts each
    // snippet has (0: none; show the email's own subject or nothing).
    #[swift_bridge(swift_repr = "struct")]
    struct FfiSearchRow {
        found: FfiFound,
        subject_parts: usize,
        preview_parts: usize,
    }

    #[swift_bridge(already_declared)]
    enum FfiError {}

    #[swift_bridge(already_declared)]
    enum FfiResponse {}

    extern "Rust" {
        #[swift_bridge(already_declared)]
        type FfiJmapSession;
        #[swift_bridge(already_declared)]
        type FfiMessageList;

        // The cache's hits for `query` (#222's language) in this account (or
        // every account under in:all), and "did you mean" if there are none.
        async fn search_cache(
            self: &FfiJmapSession,
            query: String,
            order: FfiSearchOrder,
        ) -> Result<FfiSearch, FfiError>;
        // This account's next page of `search` from its server, merged in:
        // the first page, else the one after the last. Its failure is the
        // search's (failure_*), not an error. Nothing if a page is out.
        // Returns where the servers stand then. (Not Result<(), FfiError>:
        // mod.rs's bridge declares that, and a second one is a second C type.)
        async fn search_server(
            self: &FfiJmapSession,
            search: FfiSearch,
        ) -> Result<FfiServerState, FfiError>;
    }

    extern "Rust" {
        // One search's rows: shared, so each server's task merges into it.
        type FfiSearch;

        // Another handle on the same search, for a server's task.
        fn handle(&self) -> FfiSearch;
        // The accounts whose servers to ask: this one, or every one of
        // `accounts` under in:all.
        fn accounts_to_ask(&self, accounts: Vec<String>) -> Vec<String>;
        // The accounts whose server has another page ("Load more").
        fn more_accounts(&self) -> Vec<String>;
        // "Did you mean": the whole search, corrected; empty if none.
        fn suggestion(&self) -> String;
        fn server_state(&self) -> FfiServerState;
        // The accounts whose server failed: their rows are the cache's only.
        fn failure_count(&self) -> usize;
        fn failure_account_at(&self, index: usize) -> String;
        // What to do about it (core policy::respond); Report past the end.
        fn failure_response_at(&self, index: usize) -> FfiResponse;
        // The rows as they stand, in the search's order.
        fn rows(&self) -> FfiSearchRows;
    }

    extern "Rust" {
        type FfiSearchRows;

        fn row_count(&self) -> usize;
        // The email that stands for each row's thread, in the same order.
        fn emails(&self) -> FfiMessageList;
        fn row_at(&self, index: usize) -> Option<FfiSearchRow>;
        fn subject_part_at(&self, index: usize, part: usize) -> Option<FfiSnippetPart>;
        fn preview_part_at(&self, index: usize, part: usize) -> Option<FfiSnippetPart>;
    }

    extern "Rust" {
        // For the Swift boundary tests (fixtures.rs, #33).
        fn ffi_fixture_search() -> FfiSearch;
    }
}

pub(in crate::bridge) use ffi_search::{
    FfiFound, FfiSearchOrder, FfiSearchRow, FfiServerState, FfiSnippetKind, FfiSnippetPart,
};
