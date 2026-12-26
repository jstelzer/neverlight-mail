//! Message contents (`message_queries`, `body_queries`, `search_queries`):
//! save and remove messages, the delta batch, bodies, and search.

use crate::engine::store::CacheHandle;
use crate::engine::store::error::CacheError;

use crate::engine::models::{AttachmentData, MessageSummary};
use crate::engine::search::{SearchOrder, Suggestion};
use crate::engine::store::commands::CacheCmd;
use crate::engine::store::{BatchCreated, BatchSaved, Saved, StateBase};

impl CacheHandle {
    #[cfg(any(test, feature = "server-tests"))]
    pub async fn save_messages(
        &self,
        account_id: String,
        messages: Vec<MessageSummary>,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::SaveMessages {
            account_id,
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

    /// Remove an email moved on the server, if the Email state is still
    /// `base`, the one read before the move (#305).
    pub(crate) async fn remove_message(
        &self,
        account_id: String,
        email_id: String,
        base: StateBase,
    ) -> Result<Saved, CacheError> {
        self.ask(|reply| CacheCmd::RemoveMessage {
            account_id,
            email_id,
            base,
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

    /// Atomic: remove destroyed + save created/updated + set the `Email`
    /// state to `state`; only if it's still `since` (#269).
    pub(crate) async fn delta_email_batch(
        &self,
        account_id: String,
        remove_ids: Vec<String>,
        messages: Vec<MessageSummary>,
        since: StateBase,
        state: String,
        created: BatchCreated,
    ) -> Result<BatchSaved, CacheError> {
        self.ask(|reply| CacheCmd::DeltaEmailBatch {
            created,
            account_id,
            remove_ids,
            messages,
            since,
            state,
            reply,
        })
        .await
    }

    /// A run of the sorting rules covered these emails: no later sync hands
    /// them out again (#388).
    pub(crate) async fn sorted_new(
        &self,
        account_id: String,
        email_ids: Vec<String>,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::SortedNew {
            account_id,
            email_ids,
            reply,
        })
        .await
    }

    /// The account's cached messages `query` finds, at most 200, in `order`.
    pub async fn search(
        &self,
        account_id: String,
        query: String,
        order: SearchOrder,
    ) -> Result<Vec<MessageSummary>, CacheError> {
        self.ask(|reply| CacheCmd::Search {
            account_id,
            query,
            order,
            reply,
        })
        .await
    }

    /// "Did you mean" for a search that found nothing (#222 step 5): the
    /// search with its words that no indexed word starts with replaced by
    /// the closest that does, if that finds something in the account.
    pub async fn suggest(
        &self,
        account_id: String,
        query: String,
    ) -> Result<Option<Suggestion>, CacheError> {
        self.ask(|reply| CacheCmd::Suggest {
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
