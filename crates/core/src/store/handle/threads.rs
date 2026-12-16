//! The thread view (`thread_queries`, `coverage_queries`): thread list pages
//! and rows, conversations, and how far down a mailbox the cache is complete.

use crate::engine::store::CacheHandle;
use crate::engine::store::error::CacheError;

use crate::engine::models::{
    CachedThreadPage, Coverage, FetchedThreadPage, MessageSummary, ThreadCursor, ThreadPageRequest,
    ThreadSummary,
};
use crate::engine::store::commands::CacheCmd;
use crate::engine::store::{Saved, StateBase};

impl CacheHandle {
    /// One page of a mailbox's thread list, continuing strictly after `after`.
    pub async fn load_threads(
        &self,
        account_id: String,
        mailbox_id: String,
        after: Option<ThreadCursor>,
        limit: u32,
    ) -> Result<CachedThreadPage, CacheError> {
        self.ask(|reply| CacheCmd::LoadThreads {
            account_id,
            mailbox_id,
            after,
            limit,
            reply,
        })
        .await
    }

    /// How far down `mailbox_id` the cache is complete.
    pub async fn get_coverage(
        &self,
        account_id: String,
        mailbox_id: String,
    ) -> Result<Coverage, CacheError> {
        self.ask(|reply| CacheCmd::GetCoverage {
            account_id,
            mailbox_id,
            reply,
        })
        .await
    }

    /// Atomic: save a fetched thread page, update coverage, seed `Email`
    /// state; only if the `Email` state is still `base` (#269).
    pub(crate) async fn save_thread_page(
        &self,
        account_id: String,
        mailbox_id: String,
        request: ThreadPageRequest,
        page: FetchedThreadPage,
        base: StateBase,
    ) -> Result<Saved, CacheError> {
        self.ask(|reply| CacheCmd::SaveThreadPage {
            account_id,
            mailbox_id,
            request,
            page,
            base,
            reply,
        })
        .await
    }

    /// Forget the account's cached emails, coverage, mailbox membership and
    /// `Email` state (after `cannotCalculateChanges`, #274).
    pub async fn reset_coverage(&self, account_id: String) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::ResetCoverage { account_id, reply })
            .await
    }

    /// A thread's cached emails for the conversation view, oldest first.
    pub async fn load_conversation(
        &self,
        account_id: String,
        thread_id: String,
        viewed_mailbox_id: String,
    ) -> Result<Vec<MessageSummary>, CacheError> {
        self.ask(|reply| CacheCmd::LoadConversation {
            account_id,
            thread_id,
            viewed_mailbox_id,
            reply,
        })
        .await
    }

    /// Atomic: save a thread's emails as the server reported them and remove
    /// cached emails of the thread the server no longer has; only if the
    /// `Email` state is still `base` (#269).
    pub(crate) async fn save_conversation(
        &self,
        account_id: String,
        thread_id: String,
        messages: Vec<MessageSummary>,
        base: StateBase,
    ) -> Result<Saved, CacheError> {
        self.ask(|reply| CacheCmd::SaveConversation {
            account_id,
            thread_id,
            messages,
            base,
            reply,
        })
        .await
    }

    /// One row of `mailbox_id`'s thread list as the cache has it now
    /// (pending flag changes included), or `None` if the thread has no
    /// cached email in that mailbox.
    pub async fn load_thread_row(
        &self,
        account_id: String,
        mailbox_id: String,
        thread_id: String,
    ) -> Result<Option<ThreadSummary>, CacheError> {
        self.ask(|reply| CacheCmd::LoadThreadRow {
            account_id,
            mailbox_id,
            thread_id,
            reply,
        })
        .await
    }

    /// How many emails the cache holds in `mailbox_id`.
    pub async fn count_mailbox_emails(
        &self,
        account_id: String,
        mailbox_id: String,
    ) -> Result<u32, CacheError> {
        self.ask(|reply| CacheCmd::CountMailboxEmails {
            account_id,
            mailbox_id,
            reply,
        })
        .await
    }
}

#[cfg(test)]
#[path = "threads_tests.rs"]
mod tests;
