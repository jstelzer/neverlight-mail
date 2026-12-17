//! The outbox (#11) for Swift: every send is queued, then drained.

use super::error::guarded;
use neverlight_mail_core::drafts::{self, DraftId, OutboxItem, SendState};
use neverlight_mail_core::store::Unqueued;

use super::declarations::{FfiDrained, FfiOutboxItem, FfiSendState, FfiUnqueued};
use super::ffi::FfiError;
use super::types::FfiJmapSession;

/// An account's outbox, oldest first.
pub struct FfiOutboxList {
    items: Vec<OutboxItem>,
}

impl FfiOutboxList {
    pub fn new(items: Vec<OutboxItem>) -> Self {
        Self { items }
    }

    pub fn outbox_count(&self) -> usize {
        self.items.len()
    }

    pub fn outbox_at(&self, index: usize) -> Option<FfiOutboxItem> {
        self.items.get(index).map(to_ffi_item)
    }
}

pub(super) fn to_ffi_item(item: &OutboxItem) -> FfiOutboxItem {
    let (state, attempts, next_attempt_at, error) = match &item.state {
        SendState::Queued {
            attempts,
            next_attempt_at,
            last_error,
        } => (
            FfiSendState::Queued,
            *attempts,
            Some(*next_attempt_at),
            last_error.clone(),
        ),
        SendState::Sending { .. } => (FfiSendState::Sending, 0, None, None),
        SendState::Failed { attempts, error } => {
            (FfiSendState::Failed, *attempts, None, Some(error.clone()))
        }
    };
    FfiOutboxItem {
        draft_id: item.id.as_str().to_owned(),
        to: item.to.clone(),
        subject: item.subject.clone(),
        queued_at: item.queued_at,
        state,
        attempts,
        next_attempt_at,
        error,
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl FfiJmapSession {
    /// Queue a saved draft; returns the outbox.
    pub async fn queue_draft(&self, draft_id: String) -> Result<FfiOutboxList, FfiError> {
        guarded(async move {
            drafts::outbox::queue(self.cache()?, &DraftId(draft_id)).await?;
            self.outbox().await
        })
        .await
    }

    pub async fn drain_outbox(&self) -> Result<FfiDrained, FfiError> {
        guarded(async move {
            let drained =
                drafts::outbox::drain(&self.client, self.cache()?, &self.account_id).await?;
            Ok(FfiDrained {
                sent: count(drained.sent.len()),
                failed: count(drained.failed.len()),
                next_attempt_at: drained.next_attempt_at,
            })
        })
        .await
    }

    /// Queue a failed or waiting message to go now; returns the outbox.
    pub async fn retry_outbox(&self, draft_id: String) -> Result<FfiOutboxList, FfiError> {
        guarded(async move {
            drafts::outbox::retry(self.cache()?, &DraftId(draft_id)).await?;
            self.outbox().await
        })
        .await
    }

    pub async fn unqueue_outbox(&self, draft_id: String) -> Result<FfiUnqueued, FfiError> {
        guarded(async move {
            Ok(
                match drafts::outbox::unqueue(self.cache()?, &DraftId(draft_id)).await? {
                    Unqueued::Done => FfiUnqueued::Done,
                    Unqueued::Sending => FfiUnqueued::Sending,
                    Unqueued::NotQueued => FfiUnqueued::NotQueued,
                },
            )
        })
        .await
    }

    pub async fn outbox(&self) -> Result<FfiOutboxList, FfiError> {
        guarded(async move {
            let items = drafts::outbox::list(self.cache()?, &self.account_id).await?;
            Ok(FfiOutboxList::new(items))
        })
        .await
    }
}
