use serde::{Deserialize, Serialize};

use crate::types::State;

/// A mail folder (JMAP mailbox).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Folder {
    pub name: String,
    pub path: String,
    pub unread_count: u32,
    pub total_count: u32,
    /// JMAP mailbox ID (server-assigned string).
    pub mailbox_id: String,
    /// JMAP mailbox role (inbox, drafts, sent, trash, etc.), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Sort order hint from the server.
    #[serde(default)]
    pub sort_order: u32,
}

/// Summary of a message for the list view (no body).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageSummary {
    #[serde(default)]
    pub account_id: String,
    /// JMAP email ID (server-assigned stable string).
    pub email_id: String,
    pub subject: String,
    pub from: String,
    pub to: String,
    pub date: String,
    pub is_read: bool,
    pub is_starred: bool,
    pub has_attachments: bool,
    /// JMAP thread ID (server-provided, stable string).
    pub thread_id: Option<String>,
    /// All JMAP mailbox IDs this message belongs to (from `mailboxIds` object).
    #[serde(default)]
    pub mailbox_ids: Vec<String>,
    /// Which folder the UI is showing this message in. Set by the query context
    /// (the mailbox being viewed), not by the server.
    pub context_mailbox_id: String,
    pub timestamp: i64,
    pub message_id: String,
    pub in_reply_to: Option<String>,
    pub reply_to: Option<String>,
    pub thread_depth: u32,
}

/// Where a thread-list page fetch starts on the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadPageRequest {
    /// Newest threads. Replaces the mailbox's coverage.
    Head,
    /// Threads with an in-mailbox email received at or before this unix
    /// timestamp (seconds). Extends the mailbox's coverage downward.
    OlderThan(i64),
}

/// The oldest point a mailbox's cache coverage reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverageMark {
    pub email_id: String,
    pub received_at: i64,
}

/// Whether the server has more history below a coverage mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverageEnd {
    MoreOnServer,
    Reached,
}

/// How much of a mailbox the cache holds.
///
/// Invariant for `Covered`: the cache holds every thread that has an email in
/// this mailbox received at or after `oldest.received_at`. `oldest` is `None`
/// only for a mailbox the server reported empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Coverage {
    Uncovered,
    Covered {
        oldest: Option<CoverageMark>,
        end: CoverageEnd,
    },
}

/// Keyset position in a thread list: threads sort by `latest_ts` DESC, then
/// `thread_id` ASC. A page continues strictly after its cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadCursor {
    pub latest_ts: i64,
    pub thread_id: String,
}

/// One row of a mailbox's thread list.
#[derive(Debug, Clone)]
pub struct ThreadSummary {
    pub account_id: String,
    pub thread_id: String,
    /// Newest email of the thread that is in the viewed mailbox.
    pub latest: MessageSummary,
    /// Emails in the whole conversation (all mailboxes), excluding Trash and
    /// Junk unless the viewed mailbox is Trash or Junk.
    pub message_count: u32,
    /// Unread emails of the thread in the viewed mailbox.
    pub unread_count: u32,
    /// Any email in the conversation is starred.
    pub is_starred: bool,
    /// Any email in the conversation has attachments.
    pub has_attachments: bool,
    /// Distinct senders, newest first, at most `MAX_PARTICIPANTS`.
    pub participants: Vec<String>,
}

impl ThreadSummary {
    pub const MAX_PARTICIPANTS: usize = 4;

    pub fn cursor(&self) -> ThreadCursor {
        ThreadCursor {
            latest_ts: self.latest.timestamp,
            thread_id: self.thread_id.clone(),
        }
    }
}

/// How a page read from the cache ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CachedPageEnd {
    /// A full page; continue from this cursor.
    More(ThreadCursor),
    /// The cache ran out (or the mailbox is uncovered) and the server has more.
    NeedsFetch,
    /// The cache holds the whole mailbox and this page reached its end.
    End,
}

/// A thread-list page as fetched from the server.
#[derive(Debug)]
pub struct FetchedThreadPage {
    /// Every email of every thread on the page, in any mailbox. `account_id`
    /// is empty; the caller stamps it.
    pub messages: Vec<MessageSummary>,
    /// Number of threads on the page.
    pub thread_count: usize,
    /// Oldest in-mailbox email among the page's thread representatives.
    /// `None` when the page is empty.
    pub oldest: Option<CoverageMark>,
    pub end: CoverageEnd,
    /// `Email/get` state, for seeding `Email/changes` on first sync.
    pub email_state: Option<State>,
}

/// How a thread-list page from the engine ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageEnd {
    /// Continue from this cursor.
    More(ThreadCursor),
    /// The mailbox has no more threads.
    End,
}

/// A page of a mailbox's thread list, filled from the server as needed.
#[derive(Debug, Clone)]
pub struct ThreadPage {
    pub threads: Vec<ThreadSummary>,
    pub end: PageEnd,
}

/// A page of threads read from the cache.
#[derive(Debug, Clone)]
pub struct CachedThreadPage {
    pub threads: Vec<ThreadSummary>,
    pub end: CachedPageEnd,
}

/// Per-mailbox backfill progress for background history walking.
#[derive(Debug, Clone)]
pub struct BackfillProgress {
    pub account_id: String,
    pub mailbox_id: String,
    pub position: u32,
    pub total: u32,
    pub completed: bool,
}

/// Decoded attachment data for display and saving.
#[derive(Debug, Clone)]
pub struct AttachmentData {
    pub filename: String,
    pub mime_type: String,
    pub data: Vec<u8>,
}

impl AttachmentData {
    pub fn is_image(&self) -> bool {
        self.mime_type.to_ascii_lowercase().starts_with("image/")
    }
}
