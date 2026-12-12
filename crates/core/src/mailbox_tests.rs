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
    // myRights says only mayReadItems: the rest are allowed (#103).
    assert_eq!(inbox.rights, MailboxRights::ALL);
}

#[test]
fn a_shared_read_only_mailbox_keeps_its_rights() {
    let list = vec![serde_json::json!({
        "id": "mb-team", "name": "Team",
        "myRights": {"mayReadItems": true, "maySetSeen": false, "mayAddItems": false},
    })];
    let folders = parse_mailboxes_from_list(&list).unwrap();
    let rights = folders[0].rights;
    assert!(!rights.may(crate::engine::rights::Right::SetSeen));
    assert!(!rights.may(crate::engine::rights::Right::AddItems));
    assert!(rights.may(crate::engine::rights::Right::ReadItems));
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
        rights: Default::default(),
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
