//! The swift-bridge declaration: every type and function exposed to Swift.
//! Kept alone in this file so the lint expectation in `bridge/mod.rs` covers
//! only the bridge and its generated glue, not hand-written code.

use super::*;

#[swift_bridge::bridge]
pub(super) mod ffi {
    #[swift_bridge(swift_repr = "struct")]
    struct FfiFolder {
        name: String,
        path: String,
        unread_count: u32,
        total_count: u32,
        mailbox_id: String,
        role: Option<String>,
        sort_order: u32,
    }

    #[swift_bridge(swift_repr = "struct")]
    struct FfiMessageSummary {
        email_id: String,
        account_id: String,
        subject: String,
        from: String,
        to: String,
        date: String,
        is_read: bool,
        is_starred: bool,
        has_attachments: bool,
        thread_id: Option<String>,
        mailbox_id: String,
        timestamp: i64,
        message_id: String,
        in_reply_to: Option<String>,
        reply_to: Option<String>,
    }

    // A row of a mailbox's thread list. Its newest in-mailbox email comes
    // from FfiThreadList::latest_at. `participants` is ", "-joined
    // (Vec<String> can't cross in a transparent struct).
    #[swift_bridge(swift_repr = "struct")]
    struct FfiThreadSummary {
        thread_id: String,
        account_id: String,
        mailbox_id: String,
        message_count: u32,
        unread_count: u32,
        is_starred: bool,
        has_attachments: bool,
        participants: String,
    }

    #[swift_bridge(swift_repr = "struct")]
    struct FfiAttachmentInfo {
        filename: String,
        mime_type: String,
        data_size: u64,
        is_image: bool,
    }

    #[swift_bridge(swift_repr = "struct")]
    struct FfiAccountInfo {
        id: String,
        label: String,
        jmap_url: String,
        username: String,
        email: String,
    }

    #[swift_bridge(swift_repr = "struct")]
    struct FfiBackfillBatchResult {
        mailbox_id: String,
        fetched: u32,
        position: u32,
        total: u32,
        completed: bool,
    }

    #[swift_bridge(swift_repr = "struct")]
    struct FfiBackfillProgress {
        mailbox_id: String,
        position: u32,
        total: u32,
        completed: bool,
    }

    #[swift_bridge(swift_repr = "struct")]
    struct FfiOAuthStartResult {
        auth_url: String,
        state: String,
        client_id: String,
        token_endpoint: String,
        issuer: String,
        resource: String,
        pkce_verifier: String,
    }

    #[swift_bridge(swift_repr = "struct")]
    struct FfiTokenResult {
        access_token: String,
        refresh_token: String,
    }

    // A newly authorized OAuth account, as entered in setup plus what
    // discovery/registration returned. The refresh token is passed
    // separately, as in ffi_oauth_reauth_account.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiNewOAuthAccount {
        jmap_url: String,
        username: String,
        email: String,
        label: String,
        issuer: String,
        client_id: String,
        resource: String,
        token_endpoint: String,
    }

    extern "Rust" {
        type FfiJmapSession;

        fn ffi_resolve_accounts() -> Result<FfiAccountList, String>;
        fn ffi_store_token(username: String, jmap_url: String, token: String)
            -> Result<(), String>;
        fn ffi_setup_submit(
            jmap_url: String,
            username: String,
            token: String,
            email: String,
            label: String,
        ) -> Result<(), String>;
        async fn ffi_connect_account(account_id: String) -> Result<FfiJmapSession, String>;
        async fn ffi_load_cached_folders(account_id: String) -> Result<FfiFolderList, String>;
        fn ffi_thread_page_size() -> u32;

        async fn ffi_oauth_start(
            jmap_url: String,
            redirect_uri: String,
        ) -> Result<FfiOAuthStartResult, String>;

        async fn ffi_oauth_exchange(
            token_endpoint: String,
            client_id: String,
            code: String,
            redirect_uri: String,
            pkce_verifier: String,
        ) -> Result<FfiTokenResult, String>;

        fn ffi_oauth_save_account(
            account: FfiNewOAuthAccount,
            refresh_token: String,
        ) -> Result<(), String>;

        async fn ffi_oauth_reauth_start(
            jmap_url: String,
            client_id: String,
            resource: String,
            redirect_uri: String,
        ) -> Result<FfiOAuthStartResult, String>;

        fn ffi_oauth_reauth_account(
            account_id: String,
            refresh_token: String,
        ) -> Result<(), String>;

        async fn fetch_folders(&self) -> Result<FfiFolderList, String>;
        async fn sync_email_changes(&self) -> Result<(), String>;

        async fn threads_first_page(
            &self,
            mailbox_id: String,
            limit: u32,
        ) -> Result<FfiThreadList, String>;
        async fn threads_page_after(
            &self,
            mailbox_id: String,
            after_timestamp: i64,
            after_thread_id: String,
        ) -> Result<FfiThreadList, String>;
        async fn cached_threads(
            &self,
            mailbox_id: String,
            limit: u32,
        ) -> Result<FfiThreadList, String>;

        async fn cached_conversation(
            &self,
            thread_id: String,
            mailbox_id: String,
        ) -> Result<FfiMessageList, String>;
        async fn load_conversation(
            &self,
            thread_id: String,
            mailbox_id: String,
        ) -> Result<FfiMessageList, String>;

        async fn fetch_body(&self, email_id: String) -> Result<FfiBodyResult, String>;

        async fn load_cached_folders(&self) -> Result<FfiFolderList, String>;

        async fn search(&self, query: String) -> Result<FfiMessageList, String>;

        async fn set_thread_flag(
            &self,
            mailbox_id: String,
            thread_id: String,
            latest_email_id: String,
            flag: String,
            value: bool,
        ) -> Result<(), String>;

        async fn move_thread(
            &self,
            mailbox_id: String,
            thread_id: String,
            latest_email_id: String,
            dest_mailbox_id: String,
        ) -> Result<(), String>;

        async fn send_message(
            &self,
            to: String,
            subject: String,
            body: String,
            in_reply_to: Option<String>,
            references: Option<String>,
        ) -> Result<(), String>;

        async fn send_message_with_attachments(
            &self,
            to: String,
            subject: String,
            body: String,
            in_reply_to: Option<String>,
            references: Option<String>,
            attachments: &FfiOutgoingAttachments,
        ) -> Result<(), String>;

        fn sender_address(&self) -> String;
        async fn wait_for_changes(&self) -> Result<String, String>;

        async fn backfill_batch(
            &self,
            mailbox_id: String,
        ) -> Result<FfiBackfillBatchResult, String>;
        async fn list_backfill_incomplete(&self) -> Result<FfiBackfillProgressList, String>;
        async fn reset_backfill(&self, mailbox_id: String) -> Result<(), String>;
    }

    extern "Rust" {
        type FfiOutgoingAttachments;

        fn ffi_new_attachments() -> FfiOutgoingAttachments;
        fn add(&mut self, filename: String, mime_type: String, data: Vec<u8>);
        fn count(&self) -> usize;
    }

    extern "Rust" {
        type FfiFolderList;

        fn folder_count(&self) -> usize;
        fn folder_at(&self, index: usize) -> Option<FfiFolder>;
    }

    extern "Rust" {
        type FfiMessageList;

        fn message_count(&self) -> usize;
        fn message_at(&self, index: usize) -> Option<FfiMessageSummary>;
    }

    extern "Rust" {
        type FfiThreadList;

        fn thread_count(&self) -> usize;
        fn thread_at(&self, index: usize) -> Option<FfiThreadSummary>;
        fn latest_at(&self, index: usize) -> Option<FfiMessageSummary>;
        fn has_more(&self) -> bool;
    }

    extern "Rust" {
        type FfiAccountList;

        fn account_count(&self) -> usize;
        fn account_at(&self, index: usize) -> Option<FfiAccountInfo>;
    }

    extern "Rust" {
        type FfiBackfillProgressList;

        fn progress_count(&self) -> usize;
        fn progress_at(&self, index: usize) -> Option<FfiBackfillProgress>;
    }

    extern "Rust" {
        type FfiBodyResult;

        fn body_markdown(&self) -> &str;
        fn body_plain(&self) -> &str;
        fn attachment_count(&self) -> usize;
        fn attachment_info_at(&self, index: usize) -> Option<FfiAttachmentInfo>;
        fn attachment_bytes_at(&self, index: usize) -> Vec<u8>;
    }
}
