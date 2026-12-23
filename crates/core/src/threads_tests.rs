use super::*;
use crate::engine::models::CoverageMark;

fn thread_of(emails: &[(&str, bool, bool)]) -> ThreadSummary {
    let mut latest = sample(emails[0].0);
    latest.is_read = emails[0].1;
    latest.is_starred = emails[0].2;
    let mut thread = ThreadSummary::single(latest);
    thread.mailbox_emails = emails
        .iter()
        .map(|&(id, is_read, is_starred)| ThreadEmail {
            email_id: id.into(),
            is_read,
            is_starred,
        })
        .collect();
    thread
}

fn changed_ids(changes: &[ThreadEmail]) -> Vec<&str> {
    changes.iter().map(|c| c.email_id.as_str()).collect()
}

#[test]
fn mark_read_touches_only_unread_emails() {
    let thread = thread_of(&[
        ("e3", false, false),
        ("e2", true, false),
        ("e1", false, false),
    ]);
    let changes = thread_flag_changes(&thread, FlagOp::SetSeen(true));
    assert_eq!(changed_ids(&changes), vec!["e3", "e1"]);
    assert!(changes.iter().all(|c| c.is_read));
}

#[test]
fn star_marks_only_the_newest_email() {
    let thread = thread_of(&[("e3", true, false), ("e2", true, false)]);
    let changes = thread_flag_changes(&thread, FlagOp::SetFlagged(true));
    assert_eq!(changed_ids(&changes), vec!["e3"]);
    assert!(changes[0].is_starred);
}

#[test]
fn unstar_clears_every_starred_email() {
    let thread = thread_of(&[("e3", true, false), ("e2", true, true), ("e1", true, true)]);
    let changes = thread_flag_changes(&thread, FlagOp::SetFlagged(false));
    assert_eq!(changed_ids(&changes), vec!["e2", "e1"]);
}

#[test]
fn applying_changes_updates_aggregates_and_latest() {
    let mut thread = thread_of(&[("e3", false, false), ("e2", false, false)]);
    thread.unread_count = 2;
    let changes = thread_flag_changes(&thread, FlagOp::SetSeen(true));
    thread.apply_flag_changes(&changes);
    assert_eq!(thread.unread_count, 0);
    assert!(thread.latest.is_read);

    let star = thread_flag_changes(&thread, FlagOp::SetFlagged(true));
    thread.apply_flag_changes(&star);
    assert!(thread.is_starred);
    assert!(thread.latest.is_starred);
}

fn covered(received_at: i64, end: CoverageEnd) -> Coverage {
    Coverage::Covered {
        oldest: Some(CoverageMark {
            email_id: "e".into(),
            received_at,
        }),
        end,
    }
}

#[test]
fn uncovered_mailbox_fetches_head() {
    assert_eq!(
        next_request(&Coverage::Uncovered, None),
        ThreadPageRequest::Head
    );
}

#[test]
fn covered_mailbox_fetches_below_its_mark() {
    assert_eq!(
        next_request(&covered(500, CoverageEnd::MoreOnServer), None),
        ThreadPageRequest::OlderThan(500)
    );
}

#[test]
fn progress_after_a_fetch_keeps_the_new_mark() {
    assert_eq!(
        next_request(
            &covered(400, CoverageEnd::MoreOnServer),
            Some(ThreadPageRequest::OlderThan(500))
        ),
        ThreadPageRequest::OlderThan(400)
    );
}

#[test]
fn stalled_boundary_steps_past_its_second() {
    assert_eq!(
        next_request(
            &covered(500, CoverageEnd::MoreOnServer),
            Some(ThreadPageRequest::OlderThan(500))
        ),
        ThreadPageRequest::OlderThan(499)
    );
}

#[test]
fn emails_without_a_mailbox_are_dropped_and_the_rest_stamped() {
    let mut placed = sample("e1");
    placed.mailbox_ids = vec!["inbox".into()];
    let unplaced = sample("e2");
    let kept = stamp_and_keep_placed(vec![placed, unplaced], "acct");
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].email_id, "e1");
    assert_eq!(kept[0].account_id, "acct");
}

fn sample(email_id: &str) -> MessageSummary {
    MessageSummary {
        account_id: String::new(),
        email_id: email_id.into(),
        subject: String::new(),
        from: String::new(),
        to: String::new(),
        cc: String::new(),
        date: String::new(),
        is_read: false,
        is_starred: false,
        has_attachments: false,
        thread_id: Some("t".into()),
        mailbox_ids: Vec::new(),
        timestamp: 0,
        message_id: String::new(),
        in_reply_to: None,
        reply_to: None,
    }
}
