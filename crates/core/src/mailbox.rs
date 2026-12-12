//! JMAP Mailbox methods (RFC 8621 §2).
//!
//! Mailbox/get, Mailbox/changes, Mailbox/set.

use serde_json::Value;

use crate::engine::client::{JmapClient, JmapError};
use crate::engine::models::Folder;
use crate::engine::rights::MailboxRights;

/// Properties requested from Mailbox/get (RFC 8621 §2.1).
pub(crate) const MAILBOX_PROPERTIES: &[&str] = &[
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
        .ok_or_else(|| JmapError::Protocol("Missing list in Mailbox/get response".into()))?;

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
        let rights = MailboxRights::from_json(item.get("myRights"));

        raw.push(RawMailbox {
            id,
            name,
            parent_id,
            role,
            sort_order,
            total_emails,
            unread_emails,
            rights,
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
                rights: mb.rights,
            }
        })
        .collect();

    Ok(sort_folders(folders))
}

/// Order folders as a tree: each folder is followed by its children.
/// Siblings go by role (inbox, drafts, sent, archive, trash, junk, other
/// roles, no role), then the server's sort order, then name. A folder whose
/// parent isn't in the list is treated as top-level, so nothing is dropped.
pub(crate) fn sort_folders(mut folders: Vec<Folder>) -> Vec<Folder> {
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
    rights: MailboxRights,
}

/// Fetch specific mailboxes by ID.
///
/// Sends `Mailbox/get` with an explicit `ids` list. Used by delta sync to
/// fetch only created/updated mailboxes instead of the full set.
pub(crate) async fn fetch_by_ids(
    client: &JmapClient,
    ids: &[String],
) -> Result<Vec<Folder>, JmapError> {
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
        .ok_or_else(|| JmapError::Protocol("Missing Mailbox/set response".into()))?;

    // Check for creation errors
    crate::engine::error::check_set(&mc.1, "Mailbox/set")?;

    // Extract created ID
    let created_id =
        mc.1.get("created")
            .and_then(|v| v.get("mb"))
            .and_then(|v| v.get("id"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| JmapError::Protocol("Missing created mailbox ID".into()))?;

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
        .ok_or_else(|| JmapError::Protocol("Missing Mailbox/set response".into()))?;

    crate::engine::error::check_set(&mc.1, "Mailbox/set")?;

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
        .ok_or_else(|| JmapError::Protocol("Missing Mailbox/set response".into()))?;

    crate::engine::error::check_set(&mc.1, "Mailbox/set")?;

    Ok(())
}

#[cfg(test)]
#[path = "mailbox_tests.rs"]
mod tests;
