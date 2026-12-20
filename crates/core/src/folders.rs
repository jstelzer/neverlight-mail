//! Creating, renaming and deleting folders (#331): the rules every frontend
//! shares, over `mailbox`'s requests.
//!
//! Each change reads the server's folders first, so it's checked against
//! what's there now and not a list the app loaded earlier. The caller syncs
//! the folders after.

use std::collections::HashSet;

use serde_json::{Map, Value, json};

use crate::engine::client::{JmapClient, JmapError};
use crate::engine::email;
use crate::engine::error::SetErrorKind;
use crate::engine::mailbox;
use crate::engine::models::Folder;
use crate::engine::rights::{self, MailboxRights, NotAllowed, Right};

/// Whether the account may have new top-level folders
/// (`mayCreateTopLevelMailbox`, RFC 8621 §1.3.1). A server that doesn't say
/// allows it here: it still refuses what it must.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum TopLevelFolders {
    #[default]
    Allowed,
    Refused,
}

impl TopLevelFolders {
    /// From a session's JSON, whose mail account is `mail_account`.
    pub(crate) fn of(session: &Value, mail_account: &str) -> Self {
        let may = session
            .get("accounts")
            .and_then(|a| a.get(mail_account))
            .and_then(|a| a.get("accountCapabilities"))
            .and_then(|c| c.get("urn:ietf:params:jmap:mail"))
            .and_then(|m| m.get("mayCreateTopLevelMailbox"))
            .and_then(Value::as_bool);
        match may {
            Some(false) => Self::Refused,
            Some(true) | None => Self::Allowed,
        }
    }
}

/// Why a folder wasn't created, renamed or deleted.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FolderRefusal {
    #[error("{0}")]
    NotAllowed(#[from] NotAllowed),
    #[error("This account doesn't allow new top-level folders")]
    TopLevel,
    #[error("A folder needs a name")]
    NoName,
    #[error("There's already a folder named {0} there")]
    NameTaken(String),
    /// It has a role (Inbox, Sent, Trash): mail depends on it.
    #[error("{0} is a system folder and can't be renamed or deleted")]
    System(String),
    #[error("{0} has folders in it; delete those first")]
    HasSubfolders(String),
    #[error("This account has no Trash folder to move the mail in {0} to")]
    NoTrash(String),
    /// Nothing is lost: what was moved is in Trash, the rest is still there.
    #[error("{0} still has mail (new mail may have arrived), so it wasn't deleted; try again")]
    StillHasMail(String),
    #[error("That folder is no longer on the server")]
    Gone,
}

/// May the account get a new top-level folder?
pub fn check_top_level(client: &JmapClient) -> Result<(), FolderRefusal> {
    match client.capability_accounts().top_level_folders {
        TopLevelFolders::Allowed => Ok(()),
        TopLevelFolders::Refused => Err(FolderRefusal::TopLevel),
    }
}

/// May the folder be renamed, by its rights and its role?
pub fn check_rename(
    rights: MailboxRights,
    name: &str,
    role: Option<&str>,
) -> Result<(), FolderRefusal> {
    check_not_system(name, role)?;
    Ok(rights.require(Right::Rename, name)?)
}

/// May the folder be deleted, by its rights and its role? Its subfolders
/// and its mail are [`delete`]'s to check.
pub fn check_delete(
    rights: MailboxRights,
    name: &str,
    role: Option<&str>,
) -> Result<(), FolderRefusal> {
    check_not_system(name, role)?;
    Ok(rights.require(Right::Delete, name)?)
}

fn check_not_system(name: &str, role: Option<&str>) -> Result<(), FolderRefusal> {
    match role {
        Some(_) => Err(FolderRefusal::System(name.to_owned())),
        None => Ok(()),
    }
}

/// `name` as typed, trimmed, if no other folder under `parent_id` has it.
fn free_name(
    folders: &[Folder],
    parent_id: Option<&str>,
    name: &str,
    renaming: Option<&str>,
) -> Result<String, FolderRefusal> {
    let name = name.trim();
    if name.is_empty() {
        return Err(FolderRefusal::NoName);
    }
    let taken = folders.iter().any(|f| {
        f.parent_id.as_deref() == parent_id
            && f.name == name
            && Some(f.mailbox_id.as_str()) != renaming
    });
    if taken {
        return Err(FolderRefusal::NameTaken(name.to_owned()));
    }
    Ok(name.to_owned())
}

fn find<'a>(folders: &'a [Folder], mailbox_id: &str) -> Result<&'a Folder, FolderRefusal> {
    folders
        .iter()
        .find(|f| f.mailbox_id == mailbox_id)
        .ok_or(FolderRefusal::Gone)
}

/// Create a folder named `name`, in `parent_id` or at the top level.
/// Returns its mailbox ID.
pub async fn create(
    client: &JmapClient,
    name: &str,
    parent_id: Option<&str>,
) -> Result<String, JmapError> {
    let folders = mailbox::fetch_all(client).await?;
    match parent_id {
        Some(id) => {
            let parent = find(&folders, id)?;
            parent.rights.require(Right::CreateChild, &parent.name)?;
        }
        None => check_top_level(client)?,
    }
    let name = free_name(&folders, parent_id, name, None)?;
    mailbox::create(client, &name, parent_id).await
}

/// Rename a folder; it stays where it is.
pub async fn rename(client: &JmapClient, mailbox_id: &str, name: &str) -> Result<(), JmapError> {
    let folders = mailbox::fetch_all(client).await?;
    let folder = find(&folders, mailbox_id)?;
    check_rename(folder.rights, &folder.name, folder.role.as_deref())?;
    let name = free_name(
        &folders,
        folder.parent_id.as_deref(),
        name,
        Some(mailbox_id),
    )?;
    mailbox::rename(client, mailbox_id, &name).await
}

/// Delete a folder, its mail moved to Trash first. Mail that's in another
/// folder too only leaves this one.
///
/// The folder is destroyed with `onDestroyRemoveEmails: false`, so mail that
/// arrives meanwhile makes the delete fail ([`FolderRefusal::StillHasMail`])
/// instead of being destroyed with it.
pub async fn delete(client: &JmapClient, mailbox_id: &str) -> Result<(), JmapError> {
    let folders = mailbox::fetch_all(client).await?;
    let folder = find(&folders, mailbox_id)?;
    check_delete(folder.rights, &folder.name, folder.role.as_deref())?;
    // Before any mail moves: the server would refuse only after.
    if folders
        .iter()
        .any(|f| f.parent_id.as_deref() == Some(mailbox_id))
    {
        return Err(FolderRefusal::HasSubfolders(folder.name.clone()).into());
    }

    let email_ids = email::ids_in_mailbox(client, mailbox_id).await?;
    if !email_ids.is_empty() {
        empty_to_trash(client, &folders, folder, &email_ids).await?;
    }

    match mailbox::destroy(client, mailbox_id, false).await {
        Err(JmapError::SetFailed {
            kind: SetErrorKind::MailboxHasEmail,
            ..
        }) => Err(FolderRefusal::StillHasMail(folder.name.clone()).into()),
        Err(JmapError::SetFailed {
            kind: SetErrorKind::MailboxHasChild,
            ..
        }) => Err(FolderRefusal::HasSubfolders(folder.name.clone()).into()),
        done => done,
    }
}

/// What deleting a folder with `emails` in it does to them, for the
/// question before it.
pub fn delete_warning(emails: u32) -> String {
    match emails {
        0 => "The folder is empty.".into(),
        1 => "Its message moves to Trash, unless it's in another folder too.".into(),
        n => format!("Its {n} messages move to Trash, except any that are in another folder too."),
    }
}

async fn empty_to_trash(
    client: &JmapClient,
    folders: &[Folder],
    folder: &Folder,
    email_ids: &[String],
) -> Result<(), JmapError> {
    let trash = mailbox::find_by_role(folders, "trash")
        .ok_or_else(|| FolderRefusal::NoTrash(folder.name.clone()))?;
    rights::check_move(folders, &folder.mailbox_id, &trash)?;
    let patches: Vec<(String, Value)> = email::mailboxes_of(client, email_ids)
        .await?
        .into_iter()
        .filter_map(|(id, mailboxes)| {
            let patch = leave_patch(&mailboxes, &folder.mailbox_id, &trash)?;
            Some((id, patch))
        })
        .collect();
    email::patch_batch(client, &patches).await
}

/// The `Email/set` patch that takes an email in `mailboxes` out of
/// `folder`, into Trash if it's in no other. `None` if it already left.
fn leave_patch(mailboxes: &HashSet<String>, folder: &str, trash: &str) -> Option<Value> {
    if !mailboxes.contains(folder) {
        return None;
    }
    let mut patch = Map::new();
    patch.insert(format!("mailboxIds/{folder}"), Value::Null);
    if mailboxes.len() == 1 {
        patch.insert(format!("mailboxIds/{trash}"), json!(true));
    }
    Some(Value::Object(patch))
}

#[cfg(test)]
#[path = "folders_tests.rs"]
mod tests;
