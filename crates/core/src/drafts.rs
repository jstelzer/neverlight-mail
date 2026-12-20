//! Drafts: compose state saved on the device, then copied to the server (#10).
//!
//! The local copy lives in `drafts-<app>.db`, attached to the cache
//! connection but in its own file: the cache can be thrown away and fetched
//! again, a draft can't. `CacheHandle` saves, lists, loads and discards them.
//!
//! [`push`] copies a draft to the account's Drafts mailbox, replacing its last
//! server copy; [`import`] fetches a server draft to resume it here.
//! Frontends call [`resume`], [`push_pending`] (after connecting) and
//! [`discard`], and send through the [`outbox`] (#11): queue, then drain.

use serde::{Deserialize, Serialize};

use crate::engine::models::AttachmentData;

mod fields;
mod limits;
pub(crate) mod outbox;
mod reconcile;
mod send;
mod sweep;
mod sync;

pub use limits::{AttachmentLimits, AttachmentRefusal};
pub use send::{Discarded, SendError, SendMailboxes, SendRefusal, discard, send};
pub use sync::{destroy_server_copy, import, push, push_pending, resume};

/// The most attachment bytes one draft keeps.
pub const MAX_ATTACHMENT_BYTES: usize = 25 * 1024 * 1024;

/// A draft's local identifier, made on the device. Server copies have their
/// own email IDs, which change on every sync.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DraftId(pub String);

impl DraftId {
    /// A new, random ID for a draft started on this device.
    pub fn new() -> Self {
        Self(uuid::Uuid::new_v4().to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for DraftId {
    fn default() -> Self {
        Self::new()
    }
}

/// What compose holds: everything but attachments, which are saved on their
/// own (`CacheHandle::set_draft_attachments`) so typing doesn't rewrite them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub id: DraftId,
    pub account_id: String,
    pub from: String,
    /// Recipients as typed; parsed when sent.
    pub to: String,
    pub cc: String,
    /// Blind copies (#350): on the Drafts and Sent copies, never delivered
    /// (the server removes the header, RFC 8621 §7.5).
    pub bcc: String,
    pub subject: String,
    pub body: String,
    /// Message-ID of the message replied to, as JMAP gives it: without
    /// angle brackets.
    pub in_reply_to: Option<String>,
    /// Space-separated Message-ID chain, for threading; same form.
    pub references: Option<String>,
    /// The message this draft replies to or forwards, marked when it's sent
    /// (#102).
    pub responds_to: Option<RespondsTo>,
}

/// The message a draft replies to or forwards, by its JMAP email ID. Sending
/// the draft sets `$answered` or `$forwarded` on it (RFC 8621 §4.1.1), so
/// every client shows the mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RespondsTo {
    Reply { email_id: String },
    Forward { email_id: String },
}

impl RespondsTo {
    pub fn email_id(&self) -> &str {
        match self {
            Self::Reply { email_id } | Self::Forward { email_id } => email_id,
        }
    }

    /// The keyword sending sets on the original.
    pub fn keyword(&self) -> &'static str {
        match self {
            Self::Reply { .. } => "$answered",
            Self::Forward { .. } => "$forwarded",
        }
    }
}

/// Where a draft's copy on the server stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftSync {
    /// Never copied to the server.
    LocalOnly,
    /// Edited since the server copy `server_email_id` was made.
    Behind { server_email_id: String },
    /// The server copy `server_email_id` matches the local one.
    Synced { server_email_id: String },
}

/// What a push did: where the draft stands, and what the user should be
/// told (#296).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushOutcome {
    pub sync: DraftSync,
    pub notice: Option<PushNotice>,
}

/// Something a push found about the copy it replaced (#296): the edit was
/// kept as a draft either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushNotice {
    /// It was sent (from another device, or a send whose reply was lost):
    /// this edit is a new draft, not the message that went.
    AlreadySent,
    /// Another device replaced or discarded it: Drafts may hold its
    /// version too.
    ChangedElsewhere,
}

impl PushNotice {
    /// What every app tells the user.
    pub fn message(self) -> &'static str {
        match self {
            Self::AlreadySent => "This draft was already sent. Your edit is kept as a new draft.",
            Self::ChangedElsewhere => {
                "This draft was also edited on another device. Both versions are in Drafts."
            }
        }
    }
}

/// A draft as stored: its content, attachments and sync state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedDraft {
    pub draft: Draft,
    pub attachments: Vec<AttachmentData>,
    pub sync: DraftSync,
    /// Milliseconds since the Unix epoch.
    pub updated_at: i64,
}

/// What a push needs: the draft as stored, when its attachments were last
/// replaced, and each attachment's uploaded blob, in order.
pub(crate) struct PushPlan {
    pub saved: SavedDraft,
    pub attachments_at: i64,
    pub blob_ids: Vec<Option<String>>,
}

/// What recording a pushed copy found.
pub(crate) enum Marked {
    /// Recorded as the draft's server copy. `superseded` is the copy
    /// recorded before, if any.
    Recorded {
        sync: DraftSync,
        superseded: Option<String>,
    },
    /// A push of the same or a newer version already recorded its copy, so
    /// this one isn't wanted. `DraftSync` is where the draft stands.
    Stale(DraftSync),
    /// The draft was discarded.
    Gone,
}

/// A server draft fetched to resume here: its content, attachments with
/// their blobs, and its email ID.
pub(crate) struct ImportedDraft {
    pub draft: Draft,
    pub attachments: Vec<(AttachmentData, String)>,
    pub server_email_id: String,
}

/// Where a message in the outbox stands (#11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendState {
    /// Waiting to be sent at `next_attempt_at` (ms since the epoch), after
    /// `attempts` failed tries; `last_error` is the latest.
    Queued {
        attempts: u32,
        next_attempt_at: i64,
        last_error: Option<String>,
    },
    /// One process is sending it, since `since` (ms).
    Sending { since: i64 },
    /// Refused for good: sent again only by a retry.
    Failed { attempts: u32, error: String },
}

/// One message in the outbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutboxItem {
    pub id: DraftId,
    pub account_id: String,
    pub to: String,
    pub subject: String,
    /// When it was queued (ms since the epoch).
    pub queued_at: i64,
    pub state: SendState,
}

/// One line of a drafts list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftSummary {
    pub id: DraftId,
    pub account_id: String,
    pub to: String,
    pub subject: String,
    pub sync: DraftSync,
    /// Milliseconds since the Unix epoch.
    pub updated_at: i64,
}
