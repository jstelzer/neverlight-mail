use serde_json::json;

use super::*;

fn folder(id: &str, role: Option<&str>) -> Folder {
    Folder {
        name: id.into(),
        path: id.into(),
        unread_count: 0,
        total_count: 0,
        mailbox_id: id.into(),
        role: role.map(str::to_owned),
        sort_order: 0,
        parent_id: None,
        rights: Default::default(),
    }
}

fn folders() -> Vec<Folder> {
    vec![
        folder("inbox", Some("inbox")),
        folder("junk", Some("junk")),
        folder("trash", Some("trash")),
        folder("lists", None),
    ]
}

#[test]
fn moves_into_and_out_of_junk_train_the_filter() {
    let f = folders();
    assert_eq!(
        JunkTraining::for_move(&f, "inbox", "junk"),
        JunkTraining::MarkJunk
    );
    assert_eq!(
        JunkTraining::for_move(&f, "trash", "junk"),
        JunkTraining::MarkJunk
    );
    assert_eq!(
        JunkTraining::for_move(&f, "junk", "inbox"),
        JunkTraining::MarkNotJunk
    );
    assert_eq!(
        JunkTraining::for_move(&f, "junk", "lists"),
        JunkTraining::MarkNotJunk
    );
}

#[test]
fn deleting_junk_and_other_moves_teach_nothing() {
    let f = folders();
    // Deleting spam isn't saying it's not spam.
    assert_eq!(
        JunkTraining::for_move(&f, "junk", "trash"),
        JunkTraining::Leave
    );
    assert_eq!(
        JunkTraining::for_move(&f, "inbox", "lists"),
        JunkTraining::Leave
    );
    assert_eq!(
        JunkTraining::for_move(&f, "inbox", "trash"),
        JunkTraining::Leave
    );
    // No Junk mailbox: nothing to learn.
    let no_junk = vec![folder("inbox", Some("inbox")), folder("lists", None)];
    assert_eq!(
        JunkTraining::for_move(&no_junk, "inbox", "lists"),
        JunkTraining::Leave
    );
}

#[test]
fn the_patch_moves_and_sets_the_keywords_together() {
    assert_eq!(
        move_patch("inbox", "junk", JunkTraining::MarkJunk),
        json!({
            "mailboxIds/inbox": null, "mailboxIds/junk": true,
            "keywords/$junk": true, "keywords/$notjunk": null,
        })
    );
    assert_eq!(
        move_patch("junk", "inbox", JunkTraining::MarkNotJunk),
        json!({
            "mailboxIds/junk": null, "mailboxIds/inbox": true,
            "keywords/$notjunk": true, "keywords/$junk": null,
        })
    );
    assert_eq!(
        move_patch("inbox", "lists", JunkTraining::Leave),
        json!({ "mailboxIds/inbox": null, "mailboxIds/lists": true })
    );
}
