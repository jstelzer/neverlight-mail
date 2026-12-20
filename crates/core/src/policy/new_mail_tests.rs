use super::*;

fn folder(id: &str, role: Option<&str>, unread: u32) -> Folder {
    Folder {
        name: id.into(),
        path: id.into(),
        unread_count: unread,
        total_count: 10,
        mailbox_id: id.into(),
        role: role.map(str::to_owned),
        sort_order: 0,
        parent_id: None,
        rights: Default::default(),
    }
}

/// Inbox, a plain folder and Junk with these unread counts.
fn folders(inbox: u32, work: u32, junk: u32) -> Vec<Folder> {
    vec![
        folder("in", Some("inbox"), inbox),
        folder("work", None, work),
        folder("junk", Some("junk"), junk),
    ]
}

#[test]
fn only_a_count_that_went_up_is_new_mail() {
    let mut watch = NewMailWatch::default();
    let before = folders(2, 1, 0);
    assert_eq!(watch.synced(&before, &before), None);
    assert_eq!(watch.synced(&before, &folders(0, 0, 0)), None);
    assert_eq!(
        watch.synced(&before, &folders(3, 3, 0)),
        Some(NewMail { inbox: 1, total: 3 })
    );
}

#[test]
fn a_first_sync_and_a_new_folder_announce_nothing() {
    let mut watch = NewMailWatch::default();
    assert_eq!(watch.synced(&[], &folders(5, 5, 0)), None);
    let before = vec![folder("in", Some("inbox"), 5)];
    assert_eq!(watch.synced(&before, &folders(5, 5, 0)), None);
}

#[test]
fn spam_is_not_new_mail() {
    let mut watch = NewMailWatch::default();
    assert_eq!(watch.synced(&folders(0, 0, 0), &folders(0, 0, 4)), None);
}

#[test]
fn mail_moved_or_marked_unread_here_is_not_new() {
    let mut watch = NewMailWatch::default();
    watch.added("work", 2);
    // A sync sent before the move still shows the old counts.
    assert_eq!(watch.synced(&folders(2, 0, 0), &folders(2, 0, 0)), None);
    // One that came in with it still counts.
    assert_eq!(
        watch.synced(&folders(2, 0, 0), &folders(0, 3, 0)),
        Some(NewMail { inbox: 0, total: 1 })
    );
    // Accounted for: the next one is new.
    assert_eq!(
        watch.synced(&folders(0, 3, 0), &folders(0, 4, 0)),
        Some(NewMail { inbox: 0, total: 1 })
    );
}

#[test]
fn a_change_taken_back_or_failed_hides_no_new_mail() {
    let new = Some(NewMail { inbox: 1, total: 1 });
    let mut watch = NewMailWatch::default();
    watch.added("in", 1);
    watch.removed("in", 1);
    assert_eq!(watch.synced(&folders(0, 0, 0), &folders(1, 0, 0)), new);
    watch.added("in", 1);
    watch.failed();
    assert_eq!(watch.synced(&folders(0, 0, 0), &folders(1, 0, 0)), new);
}

#[test]
fn the_notice_gives_a_count_and_the_inbox_first() {
    let text = |inbox, total| NewMail { inbox, total }.describe();
    assert_eq!(text(1, 3), "New mail: 1 message in Inbox");
    assert_eq!(text(2, 2), "New mail: 2 messages in Inbox");
    assert_eq!(text(0, 1), "New mail: 1 message");
}
