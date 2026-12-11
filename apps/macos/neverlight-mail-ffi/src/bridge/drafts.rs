//! Drafts over the bridge (#10): compose saves locally as it changes, pushes
//! to the Drafts mailbox now and then, and sends or discards through core.

use neverlight_mail_core::drafts::{self, Discarded, Draft, DraftId, RespondsTo, SendMailboxes};
use neverlight_mail_core::models::AttachmentData;

use super::ffi::{FfiAttachmentInfo, FfiDiscarded, FfiDraft, FfiError, FfiRespondsTo};
use super::types::{FfiJmapSession, FfiOutgoingAttachments};

/// A server draft fetched to edit: its fields and attachments.
pub struct FfiResumedDraft {
    draft: Draft,
    attachments: Vec<AttachmentData>,
}

impl FfiResumedDraft {
    pub(super) fn new(draft: Draft, attachments: Vec<AttachmentData>) -> Self {
        Self { draft, attachments }
    }

    pub fn draft(&self) -> FfiDraft {
        let d = &self.draft;
        FfiDraft {
            draft_id: d.id.0.clone(),
            from: d.from.clone(),
            to: d.to.clone(),
            cc: d.cc.clone(),
            subject: d.subject.clone(),
            body: d.body.clone(),
            in_reply_to: d.in_reply_to.clone(),
            references: d.references.clone(),
            responds_to: d.responds_to.clone().into(),
        }
    }

    pub fn attachment_count(&self) -> usize {
        self.attachments.len()
    }

    pub fn attachment_info_at(&self, index: usize) -> Option<FfiAttachmentInfo> {
        self.attachments.get(index).map(|a| FfiAttachmentInfo {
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

impl FfiJmapSession {
    fn drafts_mailbox(&self) -> Result<&str, FfiError> {
        self.drafts_mailbox_id
            .as_deref()
            .ok_or_else(|| "This account has no Drafts mailbox".into())
    }

    /// Save compose's fields on the device. Fast; no network.
    pub async fn save_draft(&self, draft: FfiDraft) -> Result<(), FfiError> {
        let draft = Draft {
            id: DraftId(draft.draft_id),
            account_id: self.account_id.clone(),
            from: draft.from,
            to: draft.to,
            cc: draft.cc,
            subject: draft.subject,
            body: draft.body,
            in_reply_to: draft.in_reply_to,
            references: draft.references,
            responds_to: draft.responds_to.into(),
        };
        Ok(self.cache()?.save_draft(draft).await?)
    }

    /// Why a file of `size` bytes can't join attachments totalling
    /// `attached_bytes` under this account's limits: the server's and what a
    /// draft keeps here (#99). `None` if it fits.
    pub fn attachment_refusal(
        &self,
        attached_bytes: u64,
        filename: String,
        size: u64,
    ) -> Option<String> {
        self.client
            .attachment_limits()
            .check(attached_bytes, &filename, size)
            .err()
            .map(|r| r.to_string())
    }

    /// Replace a saved draft's attachments (save the draft first).
    pub async fn set_draft_attachments(
        &self,
        draft_id: String,
        attachments: &FfiOutgoingAttachments,
    ) -> Result<(), FfiError> {
        let cache = self.cache()?;
        Ok(cache
            .set_draft_attachments(DraftId(draft_id), attachments.items.clone())
            .await?)
    }

    /// Copy a saved draft to the Drafts mailbox, replacing its last copy.
    pub async fn push_draft(&self, draft_id: String) -> Result<(), FfiError> {
        let mailbox = self.drafts_mailbox()?;
        drafts::push(&self.client, self.cache()?, &DraftId(draft_id), mailbox).await?;
        Ok(())
    }

    /// Push every draft of this account the server doesn't have as it is
    /// here: ones saved offline, or before the app quit. Returns how many.
    pub async fn push_pending_drafts(&self) -> Result<u32, FfiError> {
        let mailbox = self.drafts_mailbox()?;
        let pushed =
            drafts::push_pending(&self.client, self.cache()?, &self.account_id, mailbox).await?;
        Ok(u32::try_from(pushed).unwrap_or(u32::MAX))
    }

    /// Send a saved draft from its From address (an identity must allow it).
    pub async fn send_draft(&self, draft_id: String) -> Result<(), FfiError> {
        let mailboxes = SendMailboxes {
            drafts: self.drafts_mailbox()?,
            sent: self
                .sent_mailbox_id
                .as_deref()
                .ok_or_else(|| FfiError::from("This account has no Sent mailbox"))?,
        };
        let id = DraftId(draft_id);
        drafts::send(
            &self.client,
            self.cache()?,
            &id,
            &self.identities,
            mailboxes,
        )
        .await?;
        Ok(())
    }

    /// Delete a draft here and on the server. If the server copy can't be
    /// destroyed (offline), it stays in Drafts; that isn't an error.
    pub async fn discard_draft(&self, draft_id: String) -> Result<FfiDiscarded, FfiError> {
        let id = DraftId(draft_id);
        Ok(
            match drafts::discard(&self.client, self.cache()?, &id).await? {
                Discarded::Everywhere => FfiDiscarded::Everywhere,
                Discarded::ServerCopyLeft { failure, .. } => FfiDiscarded::ServerCopyLeft {
                    message: failure.message,
                },
            },
        )
    }

    /// Open the Drafts-mailbox message `email_id` for editing: the local draft
    /// if this device has it, else fetched from the server.
    pub async fn resume_draft(&self, email_id: String) -> Result<FfiResumedDraft, FfiError> {
        let saved =
            drafts::resume(&self.client, self.cache()?, &self.account_id, &email_id).await?;
        Ok(FfiResumedDraft::new(saved.draft, saved.attachments))
    }
}

impl From<Option<RespondsTo>> for FfiRespondsTo {
    fn from(r: Option<RespondsTo>) -> Self {
        match r {
            None => Self::Nothing,
            Some(RespondsTo::Reply { email_id }) => Self::Reply { email_id },
            Some(RespondsTo::Forward { email_id }) => Self::Forward { email_id },
        }
    }
}

impl From<FfiRespondsTo> for Option<RespondsTo> {
    fn from(r: FfiRespondsTo) -> Self {
        match r {
            FfiRespondsTo::Nothing => None,
            FfiRespondsTo::Reply { email_id } => Some(RespondsTo::Reply { email_id }),
            FfiRespondsTo::Forward { email_id } => Some(RespondsTo::Forward { email_id }),
        }
    }
}
