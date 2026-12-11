//! Message contents (`message_queries`, `body_queries`, `search_queries`):
//! save and remove messages, the delta batch, bodies, and search.

use crate::store::CacheHandle;
use crate::store::error::CacheError;

use crate::models::{AttachmentData, MessageSummary};
use crate::store::commands::CacheCmd;

impl CacheHandle {
    pub async fn save_messages(
        &self,
        account_id: String,
        mailbox_id: String,
        messages: Vec<MessageSummary>,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::SaveMessages {
            account_id,
            mailbox_id,
            messages,
            reply,
        })
        .await
    }

    pub async fn load_body(
        &self,
        account_id: String,
        email_id: String,
    ) -> Result<Option<(String, String, Vec<AttachmentData>)>, CacheError> {
        self.ask(|reply| CacheCmd::LoadBody {
            account_id,
            email_id,
            reply,
        })
        .await
    }

    pub async fn save_body(
        &self,
        account_id: String,
        email_id: String,
        body_markdown: String,
        body_plain: String,
        attachments: Vec<AttachmentData>,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::SaveBody {
            account_id,
            email_id,
            body_markdown,
            body_plain,
            attachments,
            reply,
        })
        .await
    }

    pub async fn remove_message(
        &self,
        account_id: String,
        email_id: String,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::RemoveMessage {
            account_id,
            email_id,
            reply,
        })
        .await
    }

    /// Which of `email_ids` the cache holds (#13), in no particular order.
    pub async fn cached_email_ids(
        &self,
        account_id: String,
        email_ids: Vec<String>,
    ) -> Result<Vec<String>, CacheError> {
        self.ask(|reply| CacheCmd::CachedEmailIds {
            account_id,
            email_ids,
            reply,
        })
        .await
    }

    /// Atomic: remove destroyed + save created/updated + set state.
    pub async fn delta_email_batch(
        &self,
        account_id: String,
        remove_ids: Vec<String>,
        save_groups: Vec<(String, Vec<MessageSummary>)>,
        resource: String,
        state: String,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::DeltaEmailBatch {
            account_id,
            remove_ids,
            save_groups,
            resource,
            state,
            reply,
        })
        .await
    }

    pub async fn search(
        &self,
        account_id: String,
        query: String,
    ) -> Result<Vec<MessageSummary>, CacheError> {
        self.ask(|reply| CacheCmd::Search {
            account_id,
            query,
            reply,
        })
        .await
    }
}

#[cfg(test)]
#[path = "messages_tests.rs"]
mod tests;
