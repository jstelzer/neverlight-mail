use super::draft_sync::DraftSyncCmd;
use super::drafts::DraftCmd;
use super::error::CacheError;
use super::outbox::OutboxCmd;
use tokio::sync::oneshot;

use crate::models::{
    AttachmentData, CachedThreadPage, Coverage, FetchedThreadPage, Folder, MessageSummary,
    ThreadCursor, ThreadPageRequest, ThreadSummary,
};

#[allow(clippy::type_complexity)]
pub(super) enum CacheCmd {
    SaveFolders {
        account_id: String,
        folders: Vec<Folder>,
        reply: oneshot::Sender<Result<(), CacheError>>,
    },
    LoadFolders {
        account_id: String,
        reply: oneshot::Sender<Result<Vec<Folder>, CacheError>>,
    },
    SaveMessages {
        account_id: String,
        mailbox_id: String,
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
        reply: oneshot::Sender<Result<(), CacheError>>,
    },
    CachedEmailIds {
        account_id: String,
        email_ids: Vec<String>,
        reply: oneshot::Sender<Result<Vec<String>, CacheError>>,
    },
    Search {
        account_id: String,
        query: String,
        reply: oneshot::Sender<Result<Vec<MessageSummary>, CacheError>>,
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
        reply: oneshot::Sender<Result<(), CacheError>>,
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
        reply: oneshot::Sender<Result<(), CacheError>>,
    },
    LoadThreadRow {
        account_id: String,
        mailbox_id: String,
        thread_id: String,
        reply: oneshot::Sender<Result<Option<ThreadSummary>, CacheError>>,
    },
    UpsertFolders {
        account_id: String,
        folders: Vec<Folder>,
        reply: oneshot::Sender<Result<(), CacheError>>,
    },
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
    /// Atomic: save folders + set sync state in one transaction.
    SaveFoldersAndSetState {
        account_id: String,
        folders: Vec<Folder>,
        resource: String,
        state: String,
        reply: oneshot::Sender<Result<(), CacheError>>,
    },
    /// Atomic: upsert + remove folders + set sync state in one transaction.
    DeltaFoldersAndSetState {
        account_id: String,
        upsert: Vec<Folder>,
        remove_ids: Vec<String>,
        resource: String,
        state: String,
        reply: oneshot::Sender<Result<(), CacheError>>,
    },
    /// Atomic: remove destroyed + save created/updated + set state in one tx.
    DeltaEmailBatch {
        account_id: String,
        remove_ids: Vec<String>,
        save_groups: Vec<(String, Vec<MessageSummary>)>,
        resource: String,
        state: String,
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
    Outbox(OutboxCmd),
}
