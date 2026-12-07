use neverlight_mail_core::backfill::BackfillBatchResult;
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::models::{
    AttachmentData, BackfillProgress, Folder, MessageSummary, PageEnd, ThreadSummary,
};
use neverlight_mail_core::store::CacheHandle;

use super::ffi;

pub struct FfiJmapSession {
    pub(crate) client: JmapClient,
    pub(crate) account_id: String,
    pub(crate) cache: Option<CacheHandle>,
    pub(crate) email_address: String,
    pub(crate) identity_id: Option<String>,
    pub(crate) drafts_mailbox_id: Option<String>,
    pub(crate) sent_mailbox_id: Option<String>,
    pub(crate) max_messages_per_mailbox: Option<u32>,
    /// Receiver for SSE state-change events from the persistent listener.
    /// Each message is a comma-separated list of changed JMAP types (e.g. "Email,Mailbox").
    pub(crate) push_rx: tokio::sync::Mutex<tokio::sync::mpsc::Receiver<String>>,
}

pub struct FfiFolderList {
    items: Vec<Folder>,
}

impl FfiFolderList {
    pub fn new(items: Vec<Folder>) -> Self {
        Self { items }
    }

    pub fn folder_count(&self) -> usize {
        self.items.len()
    }

    pub fn folder_at(&self, index: usize) -> Option<ffi::FfiFolder> {
        self.items.get(index).map(to_ffi_folder)
    }
}

pub struct FfiMessageList {
    items: Vec<MessageSummary>,
}

impl FfiMessageList {
    pub fn new(items: Vec<MessageSummary>) -> Self {
        Self { items }
    }

    pub fn message_count(&self) -> usize {
        self.items.len()
    }

    pub fn message_at(&self, index: usize) -> Option<ffi::FfiMessageSummary> {
        self.items.get(index).map(to_ffi_summary)
    }
}

pub struct FfiAccountList {
    items: Vec<ffi::FfiAccountInfo>,
}

impl FfiAccountList {
    pub fn new(items: Vec<ffi::FfiAccountInfo>) -> Self {
        Self { items }
    }

    pub fn account_count(&self) -> usize {
        self.items.len()
    }

    pub fn account_at(&self, index: usize) -> Option<ffi::FfiAccountInfo> {
        self.items.get(index).map(|a| ffi::FfiAccountInfo {
            id: a.id.clone(),
            label: a.label.clone(),
            jmap_url: a.jmap_url.clone(),
            username: a.username.clone(),
            email: a.email.clone(),
        })
    }
}

pub struct FfiBodyResult {
    markdown: String,
    plain: String,
    attachments: Vec<AttachmentData>,
}

impl FfiBodyResult {
    pub fn new(markdown: String, plain: String, attachments: Vec<AttachmentData>) -> Self {
        Self {
            markdown,
            plain,
            attachments,
        }
    }

    pub fn body_markdown(&self) -> &str {
        &self.markdown
    }

    pub fn body_plain(&self) -> &str {
        &self.plain
    }

    pub fn attachment_count(&self) -> usize {
        self.attachments.len()
    }

    pub fn attachment_info_at(&self, index: usize) -> Option<ffi::FfiAttachmentInfo> {
        self.attachments.get(index).map(|a| ffi::FfiAttachmentInfo {
            filename: a.filename.clone(),
            mime_type: a.mime_type.clone(),
            data_size: a.data.len() as u64,
            is_image: a.is_image(),
        })
    }

    pub fn attachment_bytes_at(&self, index: usize) -> Vec<u8> {
        self.attachments
            .get(index)
            .map(|a| a.data.clone())
            .unwrap_or_default()
    }
}

pub struct FfiOutgoingAttachments {
    pub(crate) items: Vec<AttachmentData>,
}

pub fn ffi_new_attachments() -> FfiOutgoingAttachments {
    FfiOutgoingAttachments { items: vec![] }
}

impl FfiOutgoingAttachments {
    pub fn add(&mut self, filename: String, mime_type: String, data: Vec<u8>) {
        self.items.push(AttachmentData {
            filename,
            mime_type,
            data,
        });
    }

    pub fn count(&self) -> usize {
        self.items.len()
    }
}

pub fn to_ffi_summary(m: &MessageSummary) -> ffi::FfiMessageSummary {
    ffi::FfiMessageSummary {
        email_id: m.email_id.clone(),
        account_id: m.account_id.clone(),
        subject: m.subject.clone(),
        from: m.from.clone(),
        to: m.to.clone(),
        date: m.date.clone(),
        is_read: m.is_read,
        is_starred: m.is_starred,
        has_attachments: m.has_attachments,
        thread_id: m.thread_id.clone(),
        mailbox_id: m.context_mailbox_id.clone(),
        timestamp: m.timestamp,
        message_id: m.message_id.clone(),
        in_reply_to: m.in_reply_to.clone(),
        reply_to: m.reply_to.clone(),
    }
}

/// A run of thread-list rows: a page (with whether more follow) or a
/// single row.
pub struct FfiThreadList {
    items: Vec<ThreadSummary>,
    end: PageEnd,
}

impl FfiThreadList {
    pub fn new(items: Vec<ThreadSummary>, end: PageEnd) -> Self {
        Self { items, end }
    }

    pub fn thread_count(&self) -> usize {
        self.items.len()
    }

    pub fn thread_at(&self, index: usize) -> Option<ffi::FfiThreadSummary> {
        self.items.get(index).map(|t| ffi::FfiThreadSummary {
            thread_id: t.thread_id.clone(),
            account_id: t.account_id.clone(),
            mailbox_id: t.latest.context_mailbox_id.clone(),
            message_count: t.message_count,
            unread_count: t.unread_count,
            is_starred: t.is_starred,
            has_attachments: t.has_attachments,
            participants: t.participants.join(", "),
        })
    }

    pub fn latest_at(&self, index: usize) -> Option<ffi::FfiMessageSummary> {
        self.items.get(index).map(|t| to_ffi_summary(&t.latest))
    }

    /// More rows follow this page; continue after the last row's latest
    /// timestamp and thread ID.
    pub fn has_more(&self) -> bool {
        matches!(self.end, PageEnd::More(_))
    }
}

pub struct FfiBackfillProgressList {
    items: Vec<BackfillProgress>,
}

impl FfiBackfillProgressList {
    pub fn new(items: Vec<BackfillProgress>) -> Self {
        Self { items }
    }

    pub fn progress_count(&self) -> usize {
        self.items.len()
    }

    pub fn progress_at(&self, index: usize) -> Option<ffi::FfiBackfillProgress> {
        self.items.get(index).map(|p| ffi::FfiBackfillProgress {
            mailbox_id: p.mailbox_id.clone(),
            position: p.position,
            total: p.total,
            completed: p.completed,
        })
    }
}

pub fn to_ffi_backfill_result(r: &BackfillBatchResult) -> ffi::FfiBackfillBatchResult {
    ffi::FfiBackfillBatchResult {
        mailbox_id: r.mailbox_id.clone(),
        fetched: r.fetched,
        position: r.position,
        total: r.total,
        completed: r.completed,
    }
}

pub fn to_ffi_folder(f: &Folder) -> ffi::FfiFolder {
    ffi::FfiFolder {
        name: f.name.clone(),
        path: f.path.clone(),
        unread_count: f.unread_count,
        total_count: f.total_count,
        mailbox_id: f.mailbox_id.clone(),
        role: f.role.clone(),
        sort_order: f.sort_order,
    }
}
