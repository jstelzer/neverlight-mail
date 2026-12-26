use super::contacts::ContactCmd;
use super::draft_copies::DraftCopyCmd;
use super::draft_sync::DraftSyncCmd;
use super::drafts::DraftCmd;
use super::error::CacheError;
use super::masked_emails::MaskedEmailCmd;
use super::outbox::OutboxCmd;
use super::pending_sort::{BatchCreated, BatchSaved};
use super::sent_from::SentFromCmd;
use super::state_base::{Saved, StateBase};
use std::time::Instant;

use tokio::sync::oneshot;

use crate::engine::search::{SearchOrder, Suggestion};

use crate::engine::models::{
    AttachmentData, CachedThreadPage, Coverage, FetchedThreadPage, Folder, MessageSummary,
    ThreadCursor, ThreadPageRequest, ThreadSummary,
};

#[allow(clippy::type_complexity)]
pub(super) enum CacheCmd {
    #[cfg(any(test, feature = "server-tests"))]
    SaveFolders {
        account_id: String,
        folders: Vec<Folder>,
        reply: oneshot::Sender<Result<(), CacheError>>,
    },
    LoadFolders {
        account_id: String,
        reply: oneshot::Sender<Result<Vec<Folder>, CacheError>>,
    },
    #[cfg(any(test, feature = "server-tests"))]
    SaveMessages {
        account_id: String,
        messages: Vec<MessageSummary>,
        reply: oneshot::Sender<Result<(), CacheError>>,
    },
    LoadBody {
        account_id: String,
        email_id: String,
        reply: oneshot::Sender<Result<Option<(String, String, Vec<AttachmentData>)>, CacheError>>,
    },
    SaveBody {
        account_id: String,
        email_id: String,
        body_markdown: String,
        body_plain: String,
        attachments: Vec<AttachmentData>,
        reply: oneshot::Sender<Result<(), CacheError>>,
    },
    UpdateFlags {
        account_id: String,
        email_id: String,
        flags_local: u8,
        pending_op: String,
        reply: oneshot::Sender<Result<(), CacheError>>,
    },
    ClearPendingOp {
        account_id: String,
        email_id: String,
        flags_server: u8,
        base: StateBase,
        reply: oneshot::Sender<Result<(), CacheError>>,
    },
    RevertPendingOp {
        account_id: String,
        email_id: String,
        reply: oneshot::Sender<Result<(), CacheError>>,
    },
    RemoveMessage {
        account_id: String,
        email_id: String,
        base: StateBase,
        reply: oneshot::Sender<Result<Saved, CacheError>>,
    },
    CachedEmailIds {
        account_id: String,
        email_ids: Vec<String>,
        reply: oneshot::Sender<Result<Vec<String>, CacheError>>,
    },
    Search {
        account_id: String,
        query: String,
        order: SearchOrder,
        reply: oneshot::Sender<Result<Vec<MessageSummary>, CacheError>>,
    },
    Suggest {
        account_id: String,
        query: String,
        reply: oneshot::Sender<Result<Option<Suggestion>, CacheError>>,
    },
    LoadThreads {
        account_id: String,
        mailbox_id: String,
        after: Option<ThreadCursor>,
        limit: u32,
        reply: oneshot::Sender<Result<CachedThreadPage, CacheError>>,
    },
    GetCoverage {
        account_id: String,
        mailbox_id: String,
        reply: oneshot::Sender<Result<Coverage, CacheError>>,
    },
    SaveThreadPage {
        account_id: String,
        mailbox_id: String,
        request: ThreadPageRequest,
        page: FetchedThreadPage,
        base: StateBase,
        reply: oneshot::Sender<Result<Saved, CacheError>>,
    },
    ResetCoverage {
        account_id: String,
        reply: oneshot::Sender<Result<(), CacheError>>,
    },
    LoadConversation {
        account_id: String,
        thread_id: String,
        viewed_mailbox_id: String,
        reply: oneshot::Sender<Result<Vec<MessageSummary>, CacheError>>,
    },
    SaveConversation {
        account_id: String,
        thread_id: String,
        messages: Vec<MessageSummary>,
        base: StateBase,
        reply: oneshot::Sender<Result<Saved, CacheError>>,
    },
    LoadThreadRow {
        account_id: String,
        mailbox_id: String,
        thread_id: String,
        reply: oneshot::Sender<Result<Option<ThreadSummary>, CacheError>>,
    },
    #[cfg(any(test, feature = "server-tests"))]
    UpsertFolders {
        account_id: String,
        folders: Vec<Folder>,
        reply: oneshot::Sender<Result<(), CacheError>>,
    },
    #[cfg(any(test, feature = "server-tests"))]
    RemoveFolders {
        account_id: String,
        mailbox_ids: Vec<String>,
        reply: oneshot::Sender<Result<(), CacheError>>,
    },
    RemoveAccount {
        account_id: String,
        reply: oneshot::Sender<Result<(), CacheError>>,
    },
    GetState {
        account_id: String,
        resource: String,
        reply: oneshot::Sender<Result<Option<String>, CacheError>>,
    },
    #[cfg(any(test, feature = "server-tests"))]
    SetState {
        account_id: String,
        resource: String,
        state: String,
        reply: oneshot::Sender<Result<(), CacheError>>,
    },
    CountMailboxEmails {
        account_id: String,
        mailbox_id: String,
        reply: oneshot::Sender<Result<u32, CacheError>>,
    },
    /// Atomic: save folders + set the Mailbox state, if it's still `since`.
    SaveFoldersAndSetState {
        account_id: String,
        folders: Vec<Folder>,
        since: StateBase,
        state: String,
        reply: oneshot::Sender<Result<Saved, CacheError>>,
    },
    /// Set a state, if it's still `since`.
    AdvanceState {
        account_id: String,
        resource: String,
        since: StateBase,
        state: String,
        reply: oneshot::Sender<Result<Saved, CacheError>>,
    },
    /// Atomic: remove destroyed + save created/updated + set state in one tx.
    DeltaEmailBatch {
        created: BatchCreated,
        account_id: String,
        remove_ids: Vec<String>,
        messages: Vec<MessageSummary>,
        since: StateBase,
        state: String,
        reply: oneshot::Sender<Result<BatchSaved, CacheError>>,
    },
    /// The sorting rules covered these emails (#388).
    SortedNew {
        account_id: String,
        email_ids: Vec<String>,
        reply: oneshot::Sender<Result<(), CacheError>>,
    },
    /// Expire pending ops older than max_age_secs by reverting to server flags.
    ExpirePendingOps {
        account_id: String,
        max_age_secs: i64,
        reply: oneshot::Sender<Result<u64, CacheError>>,
    },
    Drafts(DraftCmd),
    DraftSync(DraftSyncCmd),
    DraftCopy(DraftCopyCmd),
    Outbox(OutboxCmd),
    SentFrom(SentFromCmd),
    MaskedEmail(MaskedEmailCmd),
    Contact(ContactCmd),
}

impl CacheCmd {
    /// The command's name, for the latency log.
    pub(super) fn name(&self) -> &'static str {
        match self {
            #[cfg(any(test, feature = "server-tests"))]
            CacheCmd::SaveFolders { .. } => "SaveFolders",
            CacheCmd::LoadFolders { .. } => "LoadFolders",
            #[cfg(any(test, feature = "server-tests"))]
            CacheCmd::SaveMessages { .. } => "SaveMessages",
            CacheCmd::LoadBody { .. } => "LoadBody",
            CacheCmd::SaveBody { .. } => "SaveBody",
            CacheCmd::UpdateFlags { .. } => "UpdateFlags",
            CacheCmd::ClearPendingOp { .. } => "ClearPendingOp",
            CacheCmd::RevertPendingOp { .. } => "RevertPendingOp",
            CacheCmd::RemoveMessage { .. } => "RemoveMessage",
            CacheCmd::CachedEmailIds { .. } => "CachedEmailIds",
            CacheCmd::Search { .. } => "Search",
            CacheCmd::Suggest { .. } => "Suggest",
            CacheCmd::LoadThreads { .. } => "LoadThreads",
            CacheCmd::GetCoverage { .. } => "GetCoverage",
            CacheCmd::SaveThreadPage { .. } => "SaveThreadPage",
            CacheCmd::ResetCoverage { .. } => "ResetCoverage",
            CacheCmd::LoadConversation { .. } => "LoadConversation",
            CacheCmd::SaveConversation { .. } => "SaveConversation",
            CacheCmd::LoadThreadRow { .. } => "LoadThreadRow",
            #[cfg(any(test, feature = "server-tests"))]
            CacheCmd::UpsertFolders { .. } => "UpsertFolders",
            #[cfg(any(test, feature = "server-tests"))]
            CacheCmd::RemoveFolders { .. } => "RemoveFolders",
            CacheCmd::RemoveAccount { .. } => "RemoveAccount",
            CacheCmd::GetState { .. } => "GetState",
            #[cfg(any(test, feature = "server-tests"))]
            CacheCmd::SetState { .. } => "SetState",
            CacheCmd::CountMailboxEmails { .. } => "CountMailboxEmails",
            CacheCmd::SaveFoldersAndSetState { .. } => "SaveFoldersAndSetState",
            CacheCmd::AdvanceState { .. } => "AdvanceState",
            CacheCmd::DeltaEmailBatch { .. } => "DeltaEmailBatch",
            CacheCmd::SortedNew { .. } => "SortedNew",
            CacheCmd::ExpirePendingOps { .. } => "ExpirePendingOps",
            CacheCmd::Drafts(_) => "Drafts",
            CacheCmd::DraftSync(_) => "DraftSync",
            CacheCmd::DraftCopy(_) => "DraftCopy",
            CacheCmd::Outbox(_) => "Outbox",
            CacheCmd::SentFrom(_) => "SentFrom",
            CacheCmd::MaskedEmail(_) => "MaskedEmail",
            CacheCmd::Contact(_) => "Contact",
        }
    }
}

/// A command and when it was sent, so the cache thread can tell how long it
/// waited behind others (#18).
pub(super) struct Queued {
    pub(super) cmd: CacheCmd,
    pub(super) sent: Instant,
}
