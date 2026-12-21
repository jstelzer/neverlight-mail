//! What a background task sends back to the main loop: one variant per
//! kind of result, applied by `App::apply` (`apply/dispatch.rs`).

use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::models::{Folder, PageEnd, ThreadCursor, ThreadEmail, ThreadSummary};
use neverlight_mail_core::policy::{RefreshTicket, RetryTicket};
use neverlight_mail_core::push::PushStop;

use super::*;

pub enum BgResult {
    /// The original HTML's session (#36): shown, a page, a link, closed.
    Original(super::original::OriginalUpdate),
    Folders {
        account_idx: usize,
        lane_epoch: u64,
        result: Result<Vec<Folder>, Failure>,
    },
    /// The first page of the selected mailbox's thread list.
    Threads {
        account_idx: usize,
        lane_epoch: u64,
        folder_idx: usize,
        mailbox_id: String,
        source: ThreadsSource,
        result: Result<(Vec<ThreadSummary>, PageEnd), Failure>,
    },
    /// The next page after `after` ("load more").
    MoreThreads {
        account_idx: usize,
        lane_epoch: u64,
        mailbox_id: String,
        after: ThreadCursor,
        result: Result<(Vec<ThreadSummary>, PageEnd), Failure>,
    },
    /// An opened conversation with its bodies.
    Conversation {
        account_id: String,
        lane_epoch: u64,
        thread_id: String,
        result: Result<Vec<ConversationEmail>, Failure>,
    },
    /// The folders of an account that isn't active, for its notices (#328).
    NewMailCheck {
        account_idx: usize,
        result: Result<Vec<Folder>, Failure>,
    },
    /// A conversation's mark-read wait is over (#325): marked read if it
    /// still applies (`mark_read::due`).
    MarkReadDue { thread_id: String, epoch: u64 },
    /// Flag change on a thread row completed (or failed: roll back)
    FlagOp {
        account_id: String,
        thread_id: String,
        /// The changed emails' previous flags, restored on failure
        rollback: Vec<ThreadEmail>,
        result: Result<(), Failure>,
    },
    /// Move operation completed (or failed — revert optimistic removal)
    MoveOp {
        account_id: String,
        destination_name: String,
        /// The row and the list it left, to put back on failure.
        thread: Box<Option<actions::MovedRow>>,
        result: Result<(), Failure>,
    },
    /// The cache's or a server's search hits (#222).
    Search(search::SearchResult),
    /// Drafts: saves, queues, discards, resumes (#10).
    Draft(drafts::DraftResult),
    /// The outbox: drains, its list, its actions (#11).
    Outbox(outbox::OutboxResult),
    /// A received attachment saved or opened (#40).
    Attachment(attachments::AttachmentResult),
    /// The auto-reply read or saved (#178).
    Vacation(vacation::VacationResult),
    /// Masked addresses read or changed (#177).
    MaskedEmail(masked_email::MaskedResult),
    /// Contacts synced, looked up, or listed (#179).
    Contacts(contacts::ContactsResult),
    /// A folder created, renamed or deleted (#331).
    Folder(folders::FolderResult),
    /// Sorting rules (#339): a look, a sort, the panel's choices, a save.
    Rules(rules::RulesResult),
    /// Push state changed — trigger refresh
    PushStateChanged {
        account_idx: usize,
        watch_generation: u64,
    },
    /// The push watcher stopped: reconnect or poll (core `push::watch`).
    PushStopped {
        account_idx: usize,
        watch_generation: u64,
        stop: PushStop,
    },
    /// While polling: refresh (routine).
    PollTick {
        account_idx: usize,
        watch_generation: u64,
    },
    /// Polling long enough: try push again.
    PushRetry { account_idx: usize },
    /// A failed sync's wait is over: refresh (routine), unless something
    /// synced since (core `SyncRetry`, #146).
    SyncRetry {
        account_idx: usize,
        ticket: RetryTicket,
    },
    /// Reconnect attempt completed
    Reconnected {
        account_idx: usize,
        result: Result<JmapClient, Failure>,
    },
    /// The refresh with this ticket may be stuck.
    RefreshWatchdog { ticket: RefreshTicket },
}
