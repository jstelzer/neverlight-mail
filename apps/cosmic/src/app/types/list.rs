//! The thread list and the open conversation: how the list continues, which
//! page a load is for, where a conversation came from, and its entries.

use cosmic::widget::{image, markdown};

use neverlight_mail_core::models::{AttachmentData, MessageSummary, PageEnd, ThreadCursor};

#[derive(Debug, Clone)]
pub struct ConversationEntry {
    pub email_id: String,
    pub summary: MessageSummary,
    pub markdown_items: Vec<markdown::Item>,
    pub plain_body: String,
    pub attachments: Vec<AttachmentData>,
    pub image_handles: Vec<Option<image::Handle>>,
    pub is_sent: bool,
    pub loaded: bool,
}

/// How the thread list continues below its last row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListEnd {
    More(ThreadCursor),
    LoadingMore,
    End,
}

impl From<PageEnd> for ListEnd {
    fn from(end: PageEnd) -> Self {
        match end {
            PageEnd::More(cursor) => ListEnd::More(cursor),
            PageEnd::End => ListEnd::End,
        }
    }
}

/// Which page of the list a load is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListLoad {
    /// The first page: replaces the list.
    First,
    /// The page after this cursor: appends.
    After(ThreadCursor),
}

/// Why a conversation email's body didn't load.
#[derive(Debug, Clone)]
pub enum BodyError {
    /// Not cached and the account has no session; its reconnect is already
    /// scheduled, so this asks for nothing.
    Offline,
    /// The server or cache failed: core's policy decides (#17).
    Failed(neverlight_mail_core::error::Failure),
}

impl std::fmt::Display for BodyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Offline => f.write_str("Not connected"),
            Self::Failed(failure) => failure.fmt(f),
        }
    }
}

/// Where an opened conversation's email list came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationSource {
    /// The cache, for instant display; the server's version follows.
    Cache,
    /// The server (also saved to the cache).
    Server,
}
