//! JMAP Mailbox methods (RFC 8621 §2).
//!
//! Mailbox/get, Mailbox/changes, Mailbox/set.

use serde_json::Value;

use crate::client::{JmapClient, JmapError};
use crate::models::Folder;

/// Properties requested from Mailbox/get (RFC 8621 §2.1).
const MAILBOX_PROPERTIES: &[&str] = &[
    "id",
    "name",
    "parentId",
    "role",
    "sortOrder",
    "totalEmails",
    "unreadEmails",
    "myRights",
];

/// Fetch all mailboxes for the account.
///
/// Sends `Mailbox/get` and maps the response to `Vec<Folder>`.
/// Builds hierarchical paths from parentId relationships.
pub async fn fetch_all(client: &JmapClient) -> Result<Vec<Folder>, JmapError> {
    let call = client.method(
        "Mailbox/get",
        serde_json::json!({
            "properties": MAILBOX_PROPERTIES,
        }),
        "m0",
    );

    let resp = client.call(vec![call]).await?;

    let list = resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "m0")
        .and_then(|mc| mc.1.get("list"))
        .and_then(|v| v.as_array())
        .ok_or_else(|| JmapError::RequestError("Missing list in Mailbox/get response".into()))?;

    parse_mailboxes_from_list(list)
}

/// Parse the Mailbox/get `list` array into `Vec<Folder>`.
///
/// Builds hierarchical path names from `parentId` references.
pub fn parse_mailboxes_from_list(list: &[Value]) -> Result<Vec<Folder>, JmapError> {
    // First pass: collect raw mailbox data
    let mut raw: Vec<RawMailbox> = Vec::with_capacity(list.len());
    for item in list {
        let id = item
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("(unnamed)")
            .to_string();
        let parent_id = item
            .get("parentId")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let role = item
            .get("role")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let sort_order = item.get("sortOrder").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        let total_emails = item
            .get("totalEmails")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;
        let unread_emails = item
            .get("unreadEmails")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;

        raw.push(RawMailbox {
            id,
            name,
            parent_id,
            role,
            sort_order,
            total_emails,
            unread_emails,
        });
    }

    // Build path by walking up parentId chain
    let folders: Vec<Folder> = raw
        .iter()
        .map(|mb| {
            let path = build_path(mb, &raw);
            Folder {
                name: mb.name.clone(),
                path,
                mailbox_id: mb.id.clone(),
                role: mb.role.clone(),
                sort_order: mb.sort_order,
                total_count: mb.total_emails,
                unread_count: mb.unread_emails,
                parent_id: mb.parent_id.clone(),
            }
        })
        .collect();

    Ok(sort_folders(folders))
}

/// Order folders as a tree: each folder is followed by its children.
/// Siblings go by role (inbox, drafts, sent, archive, trash, junk, other
/// roles, no role), then the server's sort order, then name. A folder whose
/// parent isn't in the list is treated as top-level, so nothing is dropped.
pub fn sort_folders(mut folders: Vec<Folder>) -> Vec<Folder> {
    folders.sort_by(|a, b| {
        role_priority(a.role.as_deref())
            .cmp(&role_priority(b.role.as_deref()))
            .then(a.sort_order.cmp(&b.sort_order))
            .then(a.name.cmp(&b.name))
    });

    let ids: std::collections::HashSet<&str> =
        folders.iter().map(|f| f.mailbox_id.as_str()).collect();
    let is_root = |f: &Folder| f.parent_id.as_deref().is_none_or(|p| !ids.contains(p));

    // Depth-first from the roots, siblings in the order sorted above.
    let mut order: Vec<usize> = Vec::with_capacity(folders.len());
    let mut placed = vec![false; folders.len()];
    let mut stack: Vec<usize> = (0..folders.len())
        .filter(|&i| is_root(&folders[i]))
        .rev()
        .collect();
    while let Some(i) = stack.pop() {
        if std::mem::replace(&mut placed[i], true) {
            continue;
        }
        order.push(i);
        let id = folders[i].mailbox_id.as_str();
        stack.extend(
            (0..folders.len())
                .filter(|&c| folders[c].parent_id.as_deref() == Some(id))
                .rev(),
        );
    }
    // A parent cycle leaves folders unreachable from any root; keep them.
    order.extend((0..folders.len()).filter(|&i| !placed[i]));

    let mut slots: Vec<Option<Folder>> = folders.into_iter().map(Some).collect();
    order.into_iter().filter_map(|i| slots[i].take()).collect()
}

/// Each folder's depth in the tree (0 for top-level), in list order.
/// Parents outside the list don't count, matching `sort_folders`.
pub fn folder_depths(folders: &[Folder]) -> Vec<usize> {
    let ids: std::collections::HashSet<&str> =
        folders.iter().map(|f| f.mailbox_id.as_str()).collect();
    let parent_of: std::collections::HashMap<&str, &str> = folders
        .iter()
        .filter_map(|f| {
            let parent = f.parent_id.as_deref()?;
            ids.contains(parent)
                .then_some((f.mailbox_id.as_str(), parent))
        })
        .collect();
    folders
        .iter()
        .map(|f| {
            // Walk up; a folder in a parent cycle counts as top-level.
            let mut chain = vec![f.mailbox_id.as_str()];
            while let Some(&parent) = parent_of.get(chain[chain.len() - 1]) {
                if chain.contains(&parent) {
                    return 0;
                }
                chain.push(parent);
            }
            chain.len() - 1
        })
        .collect()
}

/// Priority for sorting: lower = earlier. Inbox first, then standard roles, then custom.
fn role_priority(role: Option<&str>) -> u32 {
    match role {
        Some("inbox") => 0,
        Some("drafts") => 1,
        Some("sent") => 2,
        Some("archive") => 3,
        Some("trash") => 4,
        Some("junk") => 5,
        Some(_) => 6,
        None => 7,
    }
}

/// Build a hierarchical path like "Parent/Child/Grandchild".
fn build_path(mb: &RawMailbox, all: &[RawMailbox]) -> String {
    let mut parts = vec![mb.name.clone()];
    let mut current_parent = mb.parent_id.as_deref();
    let mut depth = 0;

    while let Some(pid) = current_parent {
        let Some(parent) = all.iter().find(|m| m.id == pid) else {
            break;
        };
        parts.push(parent.name.clone());
        current_parent = parent.parent_id.as_deref();
        depth += 1;
        if depth > 20 {
            break; // guard against cycles
        }
    }

    parts.reverse();
    parts.join("/")
}

struct RawMailbox {
    id: String,
    name: String,
    parent_id: Option<String>,
    role: Option<String>,
    sort_order: u32,
    total_emails: u32,
    unread_emails: u32,
}

/// Fetch specific mailboxes by ID.
///
/// Sends `Mailbox/get` with an explicit `ids` list. Used by delta sync to
/// fetch only created/updated mailboxes instead of the full set.
pub async fn fetch_by_ids(client: &JmapClient, ids: &[String]) -> Result<Vec<Folder>, JmapError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }

    // Path reconstruction needs the full ancestor chain. Fetch the full mailbox
    // list, build paths once, then keep only the requested IDs.
    let id_set: std::collections::HashSet<&str> = ids.iter().map(|id| id.as_str()).collect();
    let all = fetch_all(client).await?;
    Ok(all
        .into_iter()
        .filter(|folder| id_set.contains(folder.mailbox_id.as_str()))
        .collect())
}

/// Find the mailbox ID for a given role (e.g. "inbox", "drafts", "trash").
pub fn find_by_role(folders: &[Folder], role: &str) -> Option<String> {
    folders
        .iter()
        .find(|f| f.role.as_deref() == Some(role))
        .map(|f| f.mailbox_id.clone())
}

// ---------------------------------------------------------------------------
// Phase 4b: Mailbox management (Mailbox/set — RFC 8621 §2.4)
// ---------------------------------------------------------------------------

/// Create a new mailbox.
///
/// Returns the server-assigned mailbox ID.
pub async fn create(
    client: &JmapClient,
    name: &str,
    parent_id: Option<&str>,
) -> Result<String, JmapError> {
    let mut create_obj = serde_json::json!({ "name": name });
    if let Some(pid) = parent_id {
        create_obj["parentId"] = Value::String(pid.to_string());
    }

    let call = client.method(
        "Mailbox/set",
        serde_json::json!({
            "create": { "mb": create_obj },
        }),
        "mc0",
    );

    let resp = client.call(vec![call]).await?;
    let mc = resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "mc0")
        .ok_or_else(|| JmapError::RequestError("Missing Mailbox/set response".into()))?;

    // Check for creation errors
    if let Some(errors) = mc.1.get("notCreated").and_then(|v| v.as_object()) {
        if let Some(err) = errors.get("mb") {
            let err_type = err
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown");
            let desc = err
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            return Err(JmapError::MethodError {
                method: "Mailbox/set".into(),
                error_type: err_type.into(),
                description: desc.into(),
            });
        }
    }

    // Extract created ID
    let created_id =
        mc.1.get("created")
            .and_then(|v| v.get("mb"))
            .and_then(|v| v.get("id"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| JmapError::RequestError("Missing created mailbox ID".into()))?;

    Ok(created_id.to_string())
}

/// Rename a mailbox.
pub async fn rename(
    client: &JmapClient,
    mailbox_id: &str,
    new_name: &str,
) -> Result<(), JmapError> {
    let call = client.method(
        "Mailbox/set",
        serde_json::json!({
            "update": {
                mailbox_id: { "name": new_name },
            },
        }),
        "mr0",
    );

    let resp = client.call(vec![call]).await?;
    let mc = resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "mr0")
        .ok_or_else(|| JmapError::RequestError("Missing Mailbox/set response".into()))?;

    if let Some(errors) = mc.1.get("notUpdated").and_then(|v| v.as_object()) {
        if let Some(err) = errors.get(mailbox_id) {
            let err_type = err
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown");
            let desc = err
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            return Err(JmapError::MethodError {
                method: "Mailbox/set".into(),
                error_type: err_type.into(),
                description: desc.into(),
            });
        }
    }

    Ok(())
}

/// Delete a mailbox.
///
/// The mailbox must be empty or `on_destroy_remove_emails` must be true.
/// When `on_destroy_remove_emails` is set, the server removes contained emails
/// per its Mailbox/set semantics (behavior is server-defined).
pub async fn destroy(
    client: &JmapClient,
    mailbox_id: &str,
    on_destroy_remove_emails: bool,
) -> Result<(), JmapError> {
    let call = client.method(
        "Mailbox/set",
        serde_json::json!({
            "destroy": [mailbox_id],
            "onDestroyRemoveEmails": on_destroy_remove_emails,
        }),
        "md0",
    );

    let resp = client.call(vec![call]).await?;
    let mc = resp
        .method_responses
        .iter()
        .find(|mc| mc.2 == "md0")
        .ok_or_else(|| JmapError::RequestError("Missing Mailbox/set response".into()))?;

    if let Some(errors) = mc.1.get("notDestroyed").and_then(|v| v.as_object()) {
        if let Some(err) = errors.get(mailbox_id) {
            let err_type = err
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown");
            let desc = err
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            return Err(JmapError::MethodError {
                method: "Mailbox/set".into(),
                error_type: err_type.into(),
                description: desc.into(),
            });
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_mailbox_list() -> Vec<Value> {
        serde_json::from_value(serde_json::json!([
            {
                "id": "mb-inbox",
                "name": "Inbox",
                "parentId": null,
                "role": "inbox",
                "sortOrder": 1,
                "totalEmails": 42,
                "unreadEmails": 5,
                "myRights": {"mayReadItems": true}
            },
            {
                "id": "mb-drafts",
                "name": "Drafts",
                "parentId": null,
                "role": "drafts",
                "sortOrder": 2,
                "totalEmails": 3,
                "unreadEmails": 0,
                "myRights": {"mayReadItems": true}
            },
            {
                "id": "mb-sent",
                "name": "Sent",
                "parentId": null,
                "role": "sent",
                "sortOrder": 3,
                "totalEmails": 100,
                "unreadEmails": 0,
                "myRights": {"mayReadItems": true}
            },
            {
                "id": "mb-trash",
                "name": "Trash",
                "parentId": null,
                "role": "trash",
                "sortOrder": 4,
                "totalEmails": 10,
                "unreadEmails": 0,
                "myRights": {"mayReadItems": true}
            },
            {
                "id": "mb-projects",
                "name": "Projects",
                "parentId": null,
                "role": null,
                "sortOrder": 10,
                "totalEmails": 50,
                "unreadEmails": 2,
                "myRights": {"mayReadItems": true}
            },
            {
                "id": "mb-proj-alpha",
                "name": "Alpha",
                "parentId": "mb-projects",
                "role": null,
                "sortOrder": 1,
                "totalEmails": 20,
                "unreadEmails": 1,
                "myRights": {"mayReadItems": true}
            }
        ]))
        .unwrap()
    }

    #[test]
    fn parses_mailbox_list() {
        let list = sample_mailbox_list();
        let folders = parse_mailboxes_from_list(&list).unwrap();

        assert_eq!(folders.len(), 6);

        let inbox = folders
            .iter()
            .find(|f| f.role.as_deref() == Some("inbox"))
            .unwrap();
        assert_eq!(inbox.name, "Inbox");
        assert_eq!(inbox.mailbox_id, "mb-inbox");
        assert_eq!(inbox.total_count, 42);
        assert_eq!(inbox.unread_count, 5);
    }

    fn folder(id: &str, parent: Option<&str>, role: Option<&str>, sort_order: u32) -> Folder {
        Folder {
            name: id.into(),
            path: id.into(),
            unread_count: 0,
            total_count: 0,
            mailbox_id: id.into(),
            role: role.map(Into::into),
            sort_order,
            parent_id: parent.map(Into::into),
        }
    }

    fn ids(folders: &[Folder]) -> Vec<&str> {
        folders.iter().map(|f| f.mailbox_id.as_str()).collect()
    }

    #[test]
    fn children_follow_their_parent_in_sibling_order() {
        let folders = sort_folders(vec![
            folder("gmail-drafts", Some("gmail"), None, 0),
            folder("gmail", None, None, 0),
            folder("archives", None, None, 0),
            folder("2025", Some("archives"), None, 0),
            folder("drafts", None, Some("drafts"), 0),
            folder("inbox", None, Some("inbox"), 0),
            folder("all-mail", Some("gmail"), None, 0),
        ]);
        assert_eq!(
            ids(&folders),
            [
                "inbox",
                "drafts",
                "archives",
                "2025",
                "gmail",
                "all-mail",
                "gmail-drafts"
            ]
        );
        assert_eq!(folder_depths(&folders), [0, 0, 0, 1, 0, 1, 1]);
    }

    #[test]
    fn a_folder_whose_parent_is_missing_is_top_level() {
        let folders = sort_folders(vec![folder("child", Some("gone"), None, 0)]);
        assert_eq!(ids(&folders), ["child"]);
        assert_eq!(folder_depths(&folders), [0]);
    }

    #[test]
    fn a_parent_cycle_keeps_every_folder() {
        let folders = sort_folders(vec![
            folder("a", Some("b"), None, 0),
            folder("b", Some("a"), None, 0),
            folder("inbox", None, Some("inbox"), 0),
        ]);
        assert_eq!(ids(&folders), ["inbox", "a", "b"]);
        assert_eq!(folder_depths(&folders), [0, 0, 0]);
    }

    #[test]
    fn sorts_by_role_priority() {
        let list = sample_mailbox_list();
        let folders = parse_mailboxes_from_list(&list).unwrap();

        // Inbox should be first, then drafts, sent, trash, then custom
        assert_eq!(folders[0].role.as_deref(), Some("inbox"));
        assert_eq!(folders[1].role.as_deref(), Some("drafts"));
        assert_eq!(folders[2].role.as_deref(), Some("sent"));
        assert_eq!(folders[3].role.as_deref(), Some("trash"));
    }

    #[test]
    fn builds_hierarchical_paths() {
        let list = sample_mailbox_list();
        let folders = parse_mailboxes_from_list(&list).unwrap();

        let alpha = folders
            .iter()
            .find(|f| f.mailbox_id == "mb-proj-alpha")
            .unwrap();
        assert_eq!(alpha.path, "Projects/Alpha");
        assert_eq!(alpha.parent_id.as_deref(), Some("mb-projects"));
        assert_eq!(alpha.name, "Alpha");

        let projects = folders
            .iter()
            .find(|f| f.mailbox_id == "mb-projects")
            .unwrap();
        assert_eq!(projects.path, "Projects");
    }

    #[test]
    fn find_by_role_works() {
        let list = sample_mailbox_list();
        let folders = parse_mailboxes_from_list(&list).unwrap();

        assert_eq!(
            find_by_role(&folders, "inbox"),
            Some("mb-inbox".to_string())
        );
        assert_eq!(
            find_by_role(&folders, "trash"),
            Some("mb-trash".to_string())
        );
        assert_eq!(find_by_role(&folders, "nonexistent"), None);
    }

    #[test]
    fn handles_empty_list() {
        let folders = parse_mailboxes_from_list(&[]).unwrap();
        assert!(folders.is_empty());
    }

    #[test]
    fn handles_missing_optional_fields() {
        let list: Vec<Value> = serde_json::from_value(serde_json::json!([
            {
                "id": "mb1",
                "name": "Test"
            }
        ]))
        .unwrap();

        let folders = parse_mailboxes_from_list(&list).unwrap();
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].name, "Test");
        assert!(folders[0].role.is_none());
        assert_eq!(folders[0].sort_order, 0);
        assert_eq!(folders[0].total_count, 0);
    }

    #[test]
    fn filtering_changed_mailboxes_preserves_full_path_context() {
        let list = sample_mailbox_list();
        let folders = parse_mailboxes_from_list(&list).unwrap();

        let changed: Vec<Folder> = folders
            .into_iter()
            .filter(|f| f.mailbox_id == "mb-proj-alpha")
            .collect();

        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].path, "Projects/Alpha");
    }
}
