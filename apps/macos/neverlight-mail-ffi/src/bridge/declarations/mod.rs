//! The swift-bridge declarations, alone so the lint expectation in `bridge/mod.rs`
//! covers only bridges and their glue. One bridge per file: this one, `outbox.rs`
//! (#11), `policy.rs` (#17), `setup.rs` (#128), `vacation.rs` (#178), `masked_email.rs` (#177), `contacts.rs` (#179) and
//! `original.rs` (#35), `search.rs` (#222) and `push.rs` (#253),
//! which reuse its types
//! (`already_declared`).

use super::*;

mod contacts;
mod masked_email;
mod original;
mod outbox;
mod policy;
mod push;
mod search;
mod setup;
mod vacation;
pub(super) use contacts::{FfiContact, FfiContactsSync};
pub(super) use masked_email::{FfiMaskedAccess, FfiMaskedEmail, FfiMaskedPurpose, FfiMaskedState};
pub(super) use original::FfiOriginalKind;
pub(super) use outbox::{FfiDrained, FfiOutboxItem, FfiSendState, FfiUnqueued};
pub(super) use policy::{
    FfiDoing, FfiFinish, FfiRecovery, FfiRefreshDecision, FfiResponse, FfiRetry, FfiUrgency,
};
pub(super) use push::{FfiPushChange, FfiPushKind};
pub(super) use search::{
    FfiFound, FfiSearchOrder, FfiSearchRow, FfiServerState, FfiSnippetKind, FfiSnippetPart,
};
pub(super) use setup::{FfiOAuthGrant, FfiSavedAccount};
pub(super) use vacation::{FfiAutoReply, FfiVacationForm};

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
        parent_id: Option<String>,
        // myRights as core's MailboxRights bits (#103): opaque to Swift,
        // passed back to ffi_flag_refusal / ffi_move_refusal (policy.rs).
        rights: u16,
    }

    #[swift_bridge(swift_repr = "struct")]
    struct FfiMessageSummary {
        email_id: String,
        account_id: String,
        subject: String,
        from: String,
        to: String,
        cc: String,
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

    // A row of a mailbox's thread list; its newest in-mailbox email comes from
    // latest_at. `participants` is ", "-joined (no Vec in a transparent struct).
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

    // The message a draft replies to or forwards, by email ID: sending the
    // draft marks it $answered or $forwarded (#102).
    // Declared before FfiDraft: the C header needs it complete there.
    enum FfiRespondsTo {
        Nothing,
        Reply { email_id: String },
        Forward { email_id: String },
    }

    // A draft as compose holds it (#10). `draft_id` is made on the device and
    // never changes; recipients are as typed.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiDraft {
        draft_id: String,
        from: String,
        to: String,
        cc: String,
        subject: String,
        body: String,
        in_reply_to: Option<String>,
        references: Option<String>,
        responds_to: FfiRespondsTo,
    }

    // What discarding a draft did: gone everywhere, or gone here with its
    // server copy left in Drafts (offline), and why.
    enum FfiDiscarded {
        Everywhere,
        ServerCopyLeft { message: String },
    }

    // What a history sync batch left to do for its mailbox.
    enum FfiBackfillStep {
        Extended,
        Done,
    }

    // How an account authenticates: a stored token, or OAuth (re-authorized
    // in the browser, never typed).
    enum FfiAuthKind {
        Token,
        OAuth,
    }

    // Whether the server puts `iss` on its OAuth redirects (RFC 9207), from
    // its metadata. Carried from ffi_oauth_start to ffi_oauth_complete.
    enum FfiIssuerParameter {
        Sent,
        NotAdvertised,
    }

    // Reply to the author, or to everyone the original went to (#39).
    enum FfiReplyScope {
        Sender,
        All,
    }

    // A reply's recipients (`reply::recipients`), as compose shows them.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiReplyRecipients {
        to: String,
        cc: String,
    }

    enum FfiHistorySyncMode {
        Off,
        On,
    }

    // What re-authorizing an OAuth account needs, from its config entry.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiOAuthReauthInfo {
        account_id: String,
        username: String,
        jmap_url: String,
        issuer: String,
        client_id: String,
        resource: String,
        token_endpoint: String,
    }

    // An account as its config file has it, for the settings screen.
    // `email_addresses` is ", "-joined; `max_per_mailbox` applies only when
    // `history_sync` is On (None: no cap).
    #[swift_bridge(swift_repr = "struct")]
    struct FfiAccountSettings {
        id: String,
        label: String,
        jmap_url: String,
        username: String,
        email_addresses: String,
        auth: FfiAuthKind,
        history_sync: FfiHistorySyncMode,
        max_per_mailbox: Option<u32>,
    }

    #[swift_bridge(swift_repr = "struct")]
    struct FfiOAuthStartResult {
        auth_url: String,
        state: String,
        client_id: String,
        token_endpoint: String,
        issuer: String,
        issuer_parameter: FfiIssuerParameter,
        resource: String,
        pkce_verifier: String,
        // The optional scopes this sign-in asked for (#176): for
        // FfiOAuthCallback, so the exchange knows what was asked.
        optional_scope: String,
    }

    // The URL the sign-in page sent the system back to, with what
    // ffi_oauth_start returned for this sign-in.
    #[swift_bridge(swift_repr = "struct")]
    struct FfiOAuthCallback {
        callback_url: String,
        redirect_uri: String,
        state: String,
        issuer: String,
        issuer_parameter: FfiIssuerParameter,
        token_endpoint: String,
        client_id: String,
        resource: String,
        pkce_verifier: String,
        optional_scope: String,
    }

    #[swift_bridge(swift_repr = "struct")]
    struct FfiTokenResult {
        access_token: String,
        refresh_token: String,
        // What the server granted (#176): kept with the account, asked for
        // again on renewal.
        scope: String,
    }

    // Every bridge call's failure. Swift decides from the case, never from
    // the text: a rejected credential prompts for sign-in or a token, the
    // rest carry a message to show and say what to do about it (#14).
    enum FfiError {
        // No usable account configuration: run setup.
        NeedsSetup,
        // The server rejected this token account's credential.
        TokenNeeded {
            account_id: String,
            username: String,
            jmap_url: String,
        },
        // The server rejected this OAuth account's grant: sign in again.
        OAuthReauth {
            account_id: String,
        },
        // The connection or session is unusable: reconnect.
        Reconnect {
            message: String,
        },
        // The server asked to wait, or couldn't be reached: try later.
        RetryLater {
            message: String,
        },
        // Local state is stale: resync.
        Resync {
            message: String,
        },
        // Retrying won't help.
        Failed {
            message: String,
        },
        // A credential rejected outside connect: reconnecting prompts.
        NeedsCredentials {
            message: String,
        },
    }

    extern "Rust" {
        type FfiJmapSession;

        fn ffi_resolve_accounts() -> Result<FfiAccountList, FfiError>;
        fn ffi_store_token(
            username: String,
            jmap_url: String,
            token: String,
        ) -> Result<(), FfiError>;
        async fn ffi_connect_account(account_id: String) -> Result<FfiJmapSession, FfiError>;

        fn ffi_account_settings() -> Result<FfiAccountSettingsList, FfiError>;
        fn ffi_save_account_settings(
            settings: FfiAccountSettings,
            token: String,
        ) -> Result<(), FfiError>;
        async fn ffi_remove_account(account_id: String) -> Result<(), FfiError>;
        fn ffi_oauth_reauth_info(account_id: String) -> Result<FfiOAuthReauthInfo, FfiError>;
        async fn ffi_load_cached_folders(account_id: String) -> Result<FfiFolderList, FfiError>;
        fn ffi_thread_page_size() -> u32;

        async fn ffi_oauth_start(
            jmap_url: String,
            redirect_uri: String,
        ) -> Result<FfiOAuthStartResult, FfiError>;

        async fn ffi_oauth_complete(response: FfiOAuthCallback)
        -> Result<FfiTokenResult, FfiError>;

        fn ffi_oauth_reauth_account(
            account_id: String,
            start: FfiOAuthStartResult,
            tokens: FfiTokenResult,
        ) -> Result<(), FfiError>;

        async fn fetch_folders(&self) -> Result<FfiFolderList, FfiError>;
        async fn sync_email_changes(&self) -> Result<(), FfiError>;

        async fn threads_first_page(
            &self,
            mailbox_id: String,
            limit: u32,
        ) -> Result<FfiThreadList, FfiError>;
        async fn threads_page_after(
            &self,
            mailbox_id: String,
            after_timestamp: i64,
            after_thread_id: String,
        ) -> Result<FfiThreadList, FfiError>;
        async fn cached_threads(
            &self,
            mailbox_id: String,
            limit: u32,
        ) -> Result<FfiThreadList, FfiError>;

        async fn cached_conversation(
            &self,
            thread_id: String,
            mailbox_id: String,
        ) -> Result<FfiMessageList, FfiError>;
        async fn load_conversation(
            &self,
            thread_id: String,
            mailbox_id: String,
        ) -> Result<FfiMessageList, FfiError>;

        async fn fetch_body(&self, email_id: String) -> Result<FfiBodyResult, FfiError>;

        async fn load_cached_folders(&self) -> Result<FfiFolderList, FfiError>;

        async fn set_thread_flag(
            &self,
            mailbox_id: String,
            thread_id: String,
            latest_email_id: String,
            flag: String,
            value: bool,
        ) -> Result<(), FfiError>;

        async fn move_thread(
            &self,
            mailbox_id: String,
            thread_id: String,
            latest_email_id: String,
            dest_mailbox_id: String,
        ) -> Result<(), FfiError>;

        fn sender_address(&self) -> String;
        fn sender_choices(&self) -> Vec<String>;
        // The From addresses in order, the last sent from first (#152); the
        // first is a new message's From.
        // Never fails: swift-bridge returns an opaque type from an async
        // method only in a Result.
        async fn ordered_senders(&self) -> Result<FfiSenders, FfiError>;
        fn reply_sender(&self, recipients: String) -> String;
        // `reply_to` empty: the original has none.
        fn reply_recipients(
            &self,
            from: String,
            to: String,
            cc: String,
            reply_to: String,
            scope: FfiReplyScope,
        ) -> FfiReplyRecipients;

        async fn save_draft(&self, draft: FfiDraft) -> Result<(), FfiError>;
        fn attachment_refusal(
            &self,
            attached_bytes: u64,
            filename: String,
            size: u64,
        ) -> Option<String>;
        async fn set_draft_attachments(
            &self,
            draft_id: String,
            attachments: &FfiOutgoingAttachments,
        ) -> Result<(), FfiError>;
        async fn push_draft(&self, draft_id: String) -> Result<String, FfiError>;
        async fn push_pending_drafts(&self) -> Result<u32, FfiError>;
        async fn load_draft(&self, draft_id: String) -> Result<FfiResumedDraft, FfiError>;
        async fn discard_draft(&self, draft_id: String) -> Result<FfiDiscarded, FfiError>;
        async fn resume_draft(&self, email_id: String) -> Result<FfiResumedDraft, FfiError>;

        async fn history_sync_folders(&self) -> Result<FfiFolderList, FfiError>;
        async fn backfill_batch(&self, mailbox_id: String) -> Result<FfiBackfillStep, FfiError>;
    }

    extern "Rust" {
        type FfiOutgoingAttachments;

        fn ffi_new_attachments() -> FfiOutgoingAttachments;
        fn ffi_attachment_refusal_local(
            attached_bytes: u64,
            filename: String,
            size: u64,
        ) -> Option<String>;
        fn add(&mut self, filename: String, mime_type: String, data: Vec<u8>);
        fn count(&self) -> usize;
    }

    extern "Rust" {
        type FfiSenders;

        fn sender_count(&self) -> usize;
        fn sender_at(&self, index: usize) -> Option<String>;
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
        type FfiAccountSettingsList;

        fn settings_count(&self) -> usize;
        fn settings_at(&self, index: usize) -> Option<FfiAccountSettings>;
    }

    extern "Rust" {
        type FfiAccountList;

        fn account_count(&self) -> usize;
        fn account_at(&self, index: usize) -> Option<FfiAccountInfo>;
    }

    extern "Rust" {
        type FfiResumedDraft;

        fn draft(&self) -> FfiDraft;
        fn attachment_count(&self) -> usize;
        fn attachment_info_at(&self, index: usize) -> Option<FfiAttachmentInfo>;
        fn attachment_bytes_at(&self, index: usize) -> Vec<u8>;
    }

    // Fixed values and echoes for the Swift boundary tests (fixtures.rs, #33),
    // and an async call that panics (#283). In every build, so the bindings
    // don't differ; the app never calls them.
    extern "Rust" {
        fn ffi_fixture_folders() -> FfiFolderList;
        fn ffi_fixture_senders() -> FfiSenders;
        fn ffi_fixture_messages() -> FfiMessageList;
        fn ffi_fixture_threads() -> FfiThreadList;
        fn ffi_fixture_accounts() -> FfiAccountList;
        fn ffi_fixture_body() -> FfiBodyResult;
        fn ffi_fixture_resumed_draft() -> FfiResumedDraft;
        fn ffi_fixture_error_count() -> u32;
        fn ffi_fixture_error(index: u32) -> Result<(), FfiError>;
        fn ffi_fixture_echo_string(value: String) -> String;
        fn ffi_fixture_echo_bytes(value: Vec<u8>) -> Vec<u8>;
        fn ffi_fixture_echo_draft(value: FfiDraft) -> FfiDraft;
        fn ffi_fixture_echo_settings(value: FfiAccountSettings) -> FfiAccountSettings;
        fn ffi_fixture_echo_callback(value: FfiOAuthCallback) -> FfiOAuthCallback;
        fn ffi_fixture_echo_discarded(value: FfiDiscarded) -> FfiDiscarded;
        fn ffi_fixture_echo_scope(value: FfiReplyScope) -> FfiReplyScope;
        async fn ffi_fixture_async_panic() -> Result<u32, FfiError>;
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
