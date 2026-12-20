//! Creating, renaming and deleting folders (#331) for Swift: core's `folders`.

use neverlight_mail_core::folders;
use neverlight_mail_core::rights::{MailboxRights, Right};

use super::declarations::FfiFolderChange;
use super::error::guarded;
use super::ffi::FfiError;
use super::types::FfiJmapSession;

impl FfiJmapSession {
    pub async fn create_folder(
        &self,
        name: String,
        parent_id: Option<String>,
    ) -> Result<FfiFolderChange, FfiError> {
        guarded(async move {
            let mailbox_id = folders::create(&self.client, &name, parent_id.as_deref()).await?;
            Ok(FfiFolderChange { mailbox_id })
        })
        .await
    }

    pub async fn rename_folder(
        &self,
        mailbox_id: String,
        name: String,
    ) -> Result<FfiFolderChange, FfiError> {
        guarded(async move {
            folders::rename(&self.client, &mailbox_id, &name).await?;
            Ok(FfiFolderChange { mailbox_id })
        })
        .await
    }

    pub async fn delete_folder(&self, mailbox_id: String) -> Result<FfiFolderChange, FfiError> {
        guarded(async move {
            folders::delete(&self.client, &mailbox_id).await?;
            Ok(FfiFolderChange { mailbox_id })
        })
        .await
    }

    pub fn top_level_folder_refusal(&self) -> Option<String> {
        folders::check_top_level(&self.client)
            .err()
            .map(|r| r.to_string())
    }
}

pub fn ffi_subfolder_refusal(rights: u16, folder: String) -> Option<String> {
    MailboxRights::from_bits(Some(rights))
        .require(Right::CreateChild, &folder)
        .err()
        .map(|r| r.to_string())
}

pub fn ffi_rename_refusal(rights: u16, folder: String, role: Option<String>) -> Option<String> {
    folders::check_rename(
        MailboxRights::from_bits(Some(rights)),
        &folder,
        role.as_deref(),
    )
    .err()
    .map(|r| r.to_string())
}

pub fn ffi_delete_folder_refusal(
    rights: u16,
    folder: String,
    role: Option<String>,
) -> Option<String> {
    folders::check_delete(
        MailboxRights::from_bits(Some(rights)),
        &folder,
        role.as_deref(),
    )
    .err()
    .map(|r| r.to_string())
}
