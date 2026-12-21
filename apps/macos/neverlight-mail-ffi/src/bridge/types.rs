use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::config::HistorySync;
use neverlight_mail_core::drafts::AttachmentLimits;
use neverlight_mail_core::models::{
    AttachmentData, Folder, MessageSummary, PageEnd, ThreadSummary,
};
use neverlight_mail_core::rights::{MailboxRights, Right};
use neverlight_mail_core::store::CacheHandle;
use neverlight_mail_core::submit::Identity;

use super::ffi;

pub struct FfiJmapSession {
    pub(crate) client: JmapClient,
    pub(crate) account_id: String,
    pub(crate) cache: Option<CacheHandle>,
    pub(crate) email_address: String,
    /// The server's sending identities.
    pub(crate) identities: Vec<Identity>,
    /// From addresses to offer (`submit::sender_choices`).
    pub(crate) sender_choices: Vec<String>,
    /// The account's configured From addresses (Send as), in order.
    pub(crate) configured_from: Vec<String>,
    pub(crate) drafts_mailbox_id: Option<String>,
    pub(crate) history_sync: HistorySync,
    /// Whether it can use Masked Email (#177), decided when it connected.
    pub(crate) masked_access: neverlight_mail_core::masked_email::MaskedEmailAccess,
    /// The account's push (`bridge/push.rs`): what changed since Swift last
    /// handled it. Dropping the session stops its watch.
    pub(crate) push: std::sync::Arc<super::push::Push>,
    /// Its cached masked list's reads and changes (#256).
    pub(crate) masked_cache: super::masked_email::MaskedCache,
    /// The sorting rules it runs after each sync, and what failed (#339).
    pub(crate) rules: super::rules::SessionRules,
}

/// From addresses in order (`ordered_senders`, #152): an async method
/// can't return `Vec<String>` across the bridge.
pub struct FfiSenders {
    items: Vec<String>,
}

impl FfiSenders {
    pub fn new(items: Vec<String>) -> Self {
        Self { items }
    }

    pub fn sender_count(&self) -> usize {
        self.items.len()
    }

    pub fn sender_at(&self, index: usize) -> Option<String> {
        self.items.get(index).cloned()
    }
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
    /// The mailbox being viewed (empty for search): each email shows in it
    /// if it's in it, else in a mailbox of its own (`MessageSummary::shown_in`).
    viewed: String,
}

impl FfiMessageList {
    pub fn new(items: Vec<MessageSummary>, viewed: String) -> Self {
        Self { items, viewed }
    }

    pub fn message_count(&self) -> usize {
        self.items.len()
    }

    pub fn message_at(&self, index: usize) -> Option<ffi::FfiMessageSummary> {
        self.items
            .get(index)
            .map(|m| to_ffi_summary(m, m.shown_in(&self.viewed)))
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

/// A folder's rights when the server didn't say: everything (#103).
pub fn ffi_all_rights() -> u16 {
    MailboxRights::ALL.bits()
}

/// Why a folder with `rights` refuses the flag (`"seen"` or `"flagged"`),
/// or `None` if it allows it (#103).
pub fn ffi_flag_refusal(rights: u16, mailbox: String, flag: String) -> Option<String> {
    let right = match flag.as_str() {
        "seen" => Right::SetSeen,
        _ => Right::SetKeywords,
    };
    MailboxRights::from_bits(Some(rights))
        .require(right, &mailbox)
        .err()
        .map(|r| r.to_string())
}

/// Why mail can't move between the folders (Trash included), or `None`.
pub fn ffi_move_refusal(
    from_rights: u16,
    from_mailbox: String,
    to_rights: u16,
    to_mailbox: String,
) -> Option<String> {
    MailboxRights::from_bits(Some(from_rights))
        .require(Right::RemoveItems, &from_mailbox)
        .and_then(|()| {
            MailboxRights::from_bits(Some(to_rights)).require(Right::AddItems, &to_mailbox)
        })
        .err()
        .map(|r| r.to_string())
}

/// [`FfiJmapSession::attachment_refusal`] for an account with no session:
/// only what a draft keeps here applies.
pub fn ffi_attachment_refusal_local(
    attached_bytes: u64,
    filename: String,
    size: u64,
) -> Option<String> {
    AttachmentLimits::LOCAL
        .check(attached_bytes, &filename, size)
        .err()
        .map(|r| r.to_string())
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

pub fn to_ffi_summary(m: &MessageSummary, mailbox_id: &str) -> ffi::FfiMessageSummary {
    ffi::FfiMessageSummary {
        email_id: m.email_id.clone(),
        account_id: m.account_id.clone(),
        subject: m.subject.clone(),
        from: m.from.clone(),
        to: m.to.clone(),
        cc: m.cc.clone(),
        date: m.date.clone(),
        is_read: m.is_read,
        is_starred: m.is_starred,
        has_attachments: m.has_attachments,
        thread_id: m.thread_id.clone(),
        mailbox_id: mailbox_id.to_owned(),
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
            mailbox_id: t.mailbox_id.clone(),
            message_count: t.message_count,
            unread_count: t.unread_count,
            is_starred: t.is_starred,
            has_attachments: t.has_attachments,
            participants: t.participants.join(", "),
        })
    }

    pub fn latest_at(&self, index: usize) -> Option<ffi::FfiMessageSummary> {
        self.items
            .get(index)
            .map(|t| to_ffi_summary(&t.latest, &t.mailbox_id))
    }

    /// More rows follow this page; continue after the last row's latest
    /// timestamp and thread ID.
    pub fn has_more(&self) -> bool {
        matches!(self.end, PageEnd::More(_))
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
        parent_id: f.parent_id.clone(),
        rights: f.rights.bits(),
    }
}
