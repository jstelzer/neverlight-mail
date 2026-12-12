//! Attachment size limits (#99): the server's, and what a draft keeps here.
//!
//! The server says how big one upload may be (`maxSizeUpload`, RFC 8620 §2)
//! and how many attachment bytes one email may carry
//! (`maxSizeAttachmentsPerEmail`, RFC 8621 §1.3.1). Frontends ask
//! [`AttachmentLimits::check`] before adding a file; [`super::push`] checks
//! again before uploading, so nothing goes up that would be refused.

use crate::engine::models::AttachmentData;
use crate::engine::session::JmapSession;

use super::MAX_ATTACHMENT_BYTES;

/// How big attachments may be for one account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttachmentLimits {
    /// The largest single file the server takes, if it says.
    pub per_file: Option<u64>,
    /// The most attachment bytes per email the server takes, if it says.
    pub per_email: Option<u64>,
}

/// Why a file can't be attached, or a draft's attachments can't be sent.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AttachmentRefusal {
    #[error("{filename} is {}; this server takes files up to {}", mb(*size), mb(*limit))]
    FileTooLarge {
        filename: String,
        size: u64,
        limit: u64,
    },
    #[error("attachments would total {}; this server takes up to {} per message", mb(*total), mb(*limit))]
    OverServerTotal { total: u64, limit: u64 },
    #[error("attachments would total {}; a draft keeps up to {}", mb(*total), mb(*limit))]
    OverLocalTotal { total: u64, limit: u64 },
    /// The server refused anyway: an upload answered 413, or the message was
    /// refused as `tooLarge`. Its real limit is lower than it advertised.
    #[error("the server refused {} as too large", .what)]
    RefusedByServer { what: String },
}

impl AttachmentLimits {
    /// No server limits: only what a draft keeps here. For an account that
    /// isn't connected.
    pub const LOCAL: AttachmentLimits = AttachmentLimits {
        per_file: None,
        per_email: None,
    };

    pub fn from_session(session: &JmapSession) -> Self {
        AttachmentLimits {
            per_file: session.max_size_upload,
            per_email: session.max_size_attachments_per_email,
        }
    }

    /// Whether a file of `size` bytes named `filename` may join attachments
    /// already totalling `attached` bytes.
    pub fn check(&self, attached: u64, filename: &str, size: u64) -> Result<(), AttachmentRefusal> {
        if let Some(limit) = self.per_file
            && size > limit
        {
            return Err(AttachmentRefusal::FileTooLarge {
                filename: filename.to_owned(),
                size,
                limit,
            });
        }
        let total = attached.saturating_add(size);
        let local = MAX_ATTACHMENT_BYTES as u64;
        match self.per_email {
            Some(limit) if limit < local && total > limit => {
                Err(AttachmentRefusal::OverServerTotal { total, limit })
            }
            _ if total > local => Err(AttachmentRefusal::OverLocalTotal {
                total,
                limit: local,
            }),
            _ => Ok(()),
        }
    }

    /// [`check`](Self::check) each of `attachments` in turn.
    pub fn check_all(&self, attachments: &[AttachmentData]) -> Result<(), AttachmentRefusal> {
        let mut attached = 0u64;
        for a in attachments {
            let size = a.data.len() as u64;
            self.check(attached, &a.filename, size)?;
            attached += size;
        }
        Ok(())
    }
}

/// Bytes as megabytes for a message: whole numbers plainly, else one decimal.
fn mb(bytes: u64) -> String {
    let tenths = (bytes * 10).div_ceil(1024 * 1024);
    match tenths % 10 {
        0 => format!("{} MB", tenths / 10),
        t => format!("{}.{t} MB", tenths / 10),
    }
}

#[cfg(test)]
#[path = "limits_tests.rs"]
mod tests;
