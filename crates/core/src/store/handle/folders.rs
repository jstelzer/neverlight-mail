//! Folders and sync state (`folder_queries`): save, load, upsert and remove
//! folders, remove an account, and the per-resource sync state.

use crate::engine::store::CacheHandle;
use crate::engine::store::error::CacheError;

use crate::engine::models::Folder;
use crate::engine::store::commands::CacheCmd;

impl CacheHandle {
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

    /// Atomic: save folders + set sync state in one transaction.
    pub async fn save_folders_and_set_state(
        &self,
        account_id: String,
        folders: Vec<Folder>,
        resource: String,
        state: String,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::SaveFoldersAndSetState {
            account_id,
            folders,
            resource,
            state,
            reply,
        })
        .await
    }

    /// Atomic: upsert + remove folders + set sync state.
    pub async fn delta_folders_and_set_state(
        &self,
        account_id: String,
        upsert: Vec<Folder>,
        remove_ids: Vec<String>,
        resource: String,
        state: String,
    ) -> Result<(), CacheError> {
        self.ask(|reply| CacheCmd::DeltaFoldersAndSetState {
            account_id,
            upsert,
            remove_ids,
            resource,
            state,
            reply,
        })
        .await
    }
}

#[cfg(test)]
#[path = "folders_tests.rs"]
mod tests;
