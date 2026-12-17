//! Folders and sync state (`folder_queries`): save, load, upsert and remove
//! folders, remove an account, and the per-resource sync state.

use crate::engine::store::CacheHandle;
use crate::engine::store::error::CacheError;

use crate::engine::models::Folder;
use crate::engine::store::commands::CacheCmd;
use crate::engine::store::{Saved, StateBase};

impl CacheHandle {
    #[cfg(any(test, feature = "server-tests"))]
    pub async fn save_folders(
        &self,
        account_id: String,
        folders: Vec<Folder>,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::SaveFolders {
            account_id,
            folders,
            reply,
        })
        .await
    }

    pub async fn load_folders(&self, account_id: String) -> Result<Vec<Folder>, CacheError> {
        self.ask(|reply| CacheCmd::LoadFolders { account_id, reply })
            .await
    }

    /// Upsert folders without pruning absent ones (delta sync).
    #[cfg(any(test, feature = "server-tests"))]
    pub async fn upsert_folders(
        &self,
        account_id: String,
        folders: Vec<Folder>,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::UpsertFolders {
            account_id,
            folders,
            reply,
        })
        .await
    }

    /// Remove specific folders by mailbox ID, cascading to messages and attachments.
    #[cfg(any(test, feature = "server-tests"))]
    pub async fn remove_folders(
        &self,
        account_id: String,
        mailbox_ids: Vec<String>,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::RemoveFolders {
            account_id,
            mailbox_ids,
            reply,
        })
        .await
    }

    pub async fn remove_account(&self, account_id: String) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::RemoveAccount { account_id, reply })
            .await
    }

    pub async fn get_state(
        &self,
        account_id: String,
        resource: String,
    ) -> Result<Option<String>, CacheError> {
        self.ask(|reply| CacheCmd::GetState {
            account_id,
            resource,
            reply,
        })
        .await
    }

    #[cfg(any(test, feature = "server-tests"))]
    pub async fn set_state(
        &self,
        account_id: String,
        resource: String,
        state: String,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::SetState {
            account_id,
            resource,
            state,
            reply,
        })
        .await
    }

    /// Atomic: the server's whole folder list replaces the cache's (absent
    /// folders pruned) and the `Mailbox` state becomes `state`; only if it's
    /// still `since` (#271).
    pub(crate) async fn save_folders_and_set_state(
        &self,
        account_id: String,
        folders: Vec<Folder>,
        since: StateBase,
        state: String,
    ) -> Result<Saved, CacheError> {
        self.ask(|reply| CacheCmd::SaveFoldersAndSetState {
            account_id,
            folders,
            since,
            state,
            reply,
        })
        .await
    }

    /// The `resource` state becomes `state`, nothing else written; only if
    /// it's still `since` (#271: a delta that found no changes).
    pub(crate) async fn advance_state(
        &self,
        account_id: String,
        resource: String,
        since: StateBase,
        state: String,
    ) -> Result<Saved, CacheError> {
        self.ask(|reply| CacheCmd::AdvanceState {
            account_id,
            resource,
            since,
            state,
            reply,
        })
        .await
    }
}

#[cfg(test)]
#[path = "folders_tests.rs"]
mod tests;
