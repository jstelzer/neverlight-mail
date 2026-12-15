//! `in:<folder>`: the folder a search names, among the account's.

use crate::engine::models::Folder;

/// Why a search can't run as typed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SearchError {
    /// `in:` named no folder of the account's.
    #[error("No folder named \"{0}\"")]
    UnknownFolder(String),
}

/// The mailboxes `name` names: each folder whose name, path or role
/// (`inbox`, `sent`, `trash`, ...) it is, ignoring case. More than one when
/// folders in different places share a name.
pub(crate) fn mailbox_ids<'a>(
    name: &str,
    folders: &'a [Folder],
) -> Result<Vec<&'a str>, SearchError> {
    let wanted = name.to_lowercase();
    let ids: Vec<&str> = folders
        .iter()
        .filter(|f| {
            f.name.to_lowercase() == wanted
                || f.path.to_lowercase() == wanted
                || f.role.as_deref() == Some(wanted.as_str())
        })
        .map(|f| f.mailbox_id.as_str())
        .collect();
    if ids.is_empty() {
        return Err(SearchError::UnknownFolder(name.to_string()));
    }
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(mailbox_id: &str, path: &str, role: Option<&str>) -> Folder {
        Folder {
            name: path.rsplit('/').next().unwrap_or(path).to_string(),
            path: path.to_string(),
            unread_count: 0,
            total_count: 0,
            mailbox_id: mailbox_id.to_string(),
            role: role.map(str::to_string),
            sort_order: 0,
            parent_id: None,
            rights: Default::default(),
        }
    }

    fn folders() -> Vec<Folder> {
        vec![
            folder("mb-inbox", "INBOX", Some("inbox")),
            folder("mb-sent", "Sent Items", Some("sent")),
            folder("mb-2025", "Archive/2025", None),
            folder("mb-work-2025", "Work/2025", None),
        ]
    }

    #[test]
    fn a_folder_is_found_by_name_ignoring_case() {
        assert_eq!(mailbox_ids("sent items", &folders()), Ok(vec!["mb-sent"]));
    }

    #[test]
    fn a_folder_is_found_by_role() {
        assert_eq!(mailbox_ids("Sent", &folders()), Ok(vec!["mb-sent"]));
    }

    #[test]
    fn a_folder_is_found_by_path() {
        assert_eq!(mailbox_ids("archive/2025", &folders()), Ok(vec!["mb-2025"]));
    }

    #[test]
    fn a_shared_name_names_every_folder_with_it() {
        assert_eq!(
            mailbox_ids("2025", &folders()),
            Ok(vec!["mb-2025", "mb-work-2025"])
        );
    }

    #[test]
    fn an_unknown_folder_is_an_error() {
        assert_eq!(
            mailbox_ids("Receipts", &folders()),
            Err(SearchError::UnknownFolder("Receipts".into()))
        );
    }
}
