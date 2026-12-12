use serde::{Deserialize, Serialize};

use crate::engine::types::State;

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
    /// The parent mailbox's ID; `None` for a top-level mailbox.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// What the user may do here (`myRights`, #103).
    #[serde(default)]
    pub rights: crate::engine::rights::MailboxRights,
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
    /// Address lists, `", "`-joined display forms (`address::parse_address_list`
    /// reads them back).
    pub to: String,
    #[serde(default)]
    pub cc: String,
    pub date: String,
    pub is_read: bool,
    pub is_starred: bool,
    pub has_attachments: bool,
    /// JMAP thread ID (server-provided, stable string).
    pub thread_id: Option<String>,
    /// All JMAP mailbox IDs this message belongs to (from `mailboxIds` object).
    #[serde(default)]
    pub mailbox_ids: Vec<String>,
    pub timestamp: i64,
    pub message_id: String,
    pub in_reply_to: Option<String>,
    pub reply_to: Option<String>,
}

impl MessageSummary {
    /// The mailbox to show this email in: `viewed` if the email is in it,
    /// else the first mailbox it is in (sorted, so stable), else empty when
    /// its membership is unknown. Where it's shown is the caller's view, not
    /// the email's (#21).
    pub fn shown_in<'a>(&'a self, viewed: &'a str) -> &'a str {
        if self.mailbox_ids.iter().any(|m| m == viewed) {
            return viewed;
        }
        self.mailbox_ids.first().map_or("", String::as_str)
    }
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
    /// The mailbox this row is listed in (the viewed mailbox): where the row's
    /// actions move from and whose rights they need (#21).
    pub mailbox_id: String,
    /// Newest email of the thread that is in the viewed mailbox.
    pub latest: MessageSummary,
    /// Emails in the whole conversation (all mailboxes), excluding Trash and
    /// Junk unless the viewed mailbox is Trash or Junk.
    pub message_count: u32,
    /// Unread emails of the thread in the viewed mailbox.
    pub unread_count: u32,
    /// Any email of the thread in the viewed mailbox is starred.
    pub is_starred: bool,
    /// Any email in the conversation has attachments.
    pub has_attachments: bool,
    /// Distinct senders, newest first, at most `MAX_PARTICIPANTS`.
    pub participants: Vec<String>,
    /// The thread's emails in the viewed mailbox, newest first: what flag
    /// and move actions on the row apply to.
    pub mailbox_emails: Vec<ThreadEmail>,
}

/// One email of a thread row, with the flags its actions toggle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadEmail {
    pub email_id: String,
    pub is_read: bool,
    pub is_starred: bool,
}

impl ThreadSummary {
    pub const MAX_PARTICIPANTS: usize = 4;

    /// A row for one email on its own (search results). Its counts and
    /// actions cover only that email; opening it still shows the whole
    /// conversation.
    pub fn single(message: MessageSummary) -> Self {
        let thread_id = message
            .thread_id
            .clone()
            .unwrap_or_else(|| message.email_id.clone());
        Self {
            account_id: message.account_id.clone(),
            thread_id,
            mailbox_id: message.shown_in("").to_string(),
            message_count: 1,
            unread_count: u32::from(!message.is_read),
            is_starred: message.is_starred,
            has_attachments: message.has_attachments,
            participants: vec![message.from.clone()],
            mailbox_emails: vec![ThreadEmail {
                email_id: message.email_id.clone(),
                is_read: message.is_read,
                is_starred: message.is_starred,
            }],
            latest: message,
        }
    }

    /// Apply new flags for some of `mailbox_emails` (from
    /// `threads::thread_flag_changes`), keeping the row's aggregates and
    /// `latest` in step. For optimistic updates and their rollback.
    pub fn apply_flag_changes(&mut self, changes: &[ThreadEmail]) {
        for change in changes {
            if let Some(e) = self
                .mailbox_emails
                .iter_mut()
                .find(|e| e.email_id == change.email_id)
            {
                e.is_read = change.is_read;
                e.is_starred = change.is_starred;
            }
            if self.latest.email_id == change.email_id {
                self.latest.is_read = change.is_read;
                self.latest.is_starred = change.is_starred;
            }
        }
        self.unread_count = self.mailbox_emails.iter().filter(|e| !e.is_read).count() as u32;
        self.is_starred = self.mailbox_emails.iter().any(|e| e.is_starred);
    }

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

impl CachedPageEnd {
    /// How a cache-only page continues: without the server, a page that
    /// needs a fetch is where the list ends for now.
    pub fn offline(self) -> PageEnd {
        match self {
            Self::More(cursor) => PageEnd::More(cursor),
            Self::NeedsFetch | Self::End => PageEnd::End,
        }
    }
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

/// Decoded attachment data for display and saving.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentData {
    pub filename: String,
    pub mime_type: String,
    pub data: Vec<u8>,
}

impl AttachmentData {
    /// The type to treat it as: the sender's, unless that's missing or
    /// `application/octet-stream` (what clients send when they don't know),
    /// then the one its file name implies.
    pub fn effective_mime_type(&self) -> String {
        let declared = self.mime_type.trim().to_ascii_lowercase();
        match declared.as_str() {
            "" | "application/octet-stream" => {
                crate::engine::attachment::mime_type_for(std::path::Path::new(&self.filename))
                    .to_owned()
            }
            _ => declared,
        }
    }

    pub fn is_image(&self) -> bool {
        self.effective_mime_type().starts_with("image/")
    }

    /// Text a frontend can show as it is: `text/*` other than HTML (markup,
    /// which would need the sanitizer), and JSON.
    pub fn is_text(&self) -> bool {
        let mime = self.effective_mime_type();
        (mime.starts_with("text/") && mime != "text/html") || mime == "application/json"
    }
}
