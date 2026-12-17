//! Thread list paging and conversations: the calls frontends make.
//!
//! `threads_page` serves pages from the cache and fetches from the server
//! when the cache runs out. Head freshness is delta sync's job
//! (`sync::sync_email_changes`), so a frontend refresh is: sync changes, then
//! `threads_page(after: None)`.

use crate::engine::client::{JmapClient, JmapError};
use crate::engine::email;
use crate::engine::models::{
    CachedPageEnd, Coverage, CoverageEnd, MessageSummary, PageEnd, ThreadCursor, ThreadEmail,
    ThreadPage, ThreadPageRequest, ThreadSummary,
};
use crate::engine::rights;
use crate::engine::store::{self, CacheHandle, Saved, StateBase};
use crate::engine::types::FlagOp;

/// Threads per page of a mailbox's list. Frontends use this for the first
/// page and for each "load more".
pub const THREAD_PAGE_SIZE: u32 = 50;

/// Server fetches allowed while filling one page. Each fetch brings in up to
/// `limit` older threads, so one is normally enough; more are needed only
/// when fetched threads were already listed above the cursor.
const MAX_FETCHES_PER_PAGE: usize = 10;

/// One page of `mailbox_id`'s thread list, continuing strictly after `after`.
///
/// Reads the cache and, while it runs short and the server has more, fetches
/// older threads until the page is full or the mailbox ends.
pub async fn threads_page(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    mailbox_id: &str,
    after: Option<ThreadCursor>,
    limit: u32,
) -> Result<ThreadPage, JmapError> {
    let mut last_request = None;
    for _ in 0..MAX_FETCHES_PER_PAGE {
        let cached = cache
            .load_threads(
                account_id.to_string(),
                mailbox_id.to_string(),
                after.clone(),
                limit,
            )
            .await?;
        let end = match cached.end {
            CachedPageEnd::More(cursor) => PageEnd::More(cursor),
            CachedPageEnd::End => PageEnd::End,
            CachedPageEnd::NeedsFetch => {
                let coverage = cache
                    .get_coverage(account_id.to_string(), mailbox_id.to_string())
                    .await?;
                let request = next_request(&coverage, last_request);
                match fetch_page(client, cache, account_id, mailbox_id, request, limit).await? {
                    Saved::Written => last_request = Some(request),
                    // A sync landed meanwhile (#269): ask again, from the
                    // same coverage.
                    Saved::Stale => {}
                }
                continue;
            }
        };
        return Ok(ThreadPage {
            threads: cached.threads,
            end,
        });
    }
    Err(JmapError::Protocol(format!(
        "thread page for {mailbox_id} still short after {MAX_FETCHES_PER_PAGE} fetches"
    )))
}

/// The server request that extends coverage for a page that ran short.
///
/// If the previous fetch asked for the same boundary, coverage didn't move:
/// at least `limit` threads share the boundary second. Step past that second
/// (strict `before`) so paging makes progress; threads sharing that second
/// beyond the first page of them are skipped.
pub(crate) fn next_request(
    coverage: &Coverage,
    last: Option<ThreadPageRequest>,
) -> ThreadPageRequest {
    let Coverage::Covered {
        oldest: Some(mark),
        end: CoverageEnd::MoreOnServer,
    } = coverage
    else {
        // Uncovered. (A covered mailbox that reached its end never runs short.)
        return ThreadPageRequest::Head;
    };
    let request = ThreadPageRequest::OlderThan(mark.received_at);
    if last == Some(request) {
        log::warn!(
            "thread paging stalled at {}; skipping past that second",
            mark.received_at
        );
        return ThreadPageRequest::OlderThan(mark.received_at - 1);
    }
    request
}

/// Fetch and save one page. `Stale` if a sync moved the cache's Email state
/// while it was asked for (#269): nothing was saved.
pub(crate) async fn fetch_page(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    mailbox_id: &str,
    request: ThreadPageRequest,
    limit: u32,
) -> Result<Saved, JmapError> {
    log::debug!("threads_page: fetching {request:?} for {mailbox_id}");
    let base = email_base(cache, account_id).await?;
    let mut page = email::fetch_thread_page(client, mailbox_id, request, limit).await?;
    page.messages = stamp_and_keep_placed(page.messages, account_id);
    cache
        .save_thread_page(
            account_id.to_string(),
            mailbox_id.to_string(),
            request,
            page,
            base,
        )
        .await
        .map_err(JmapError::from)
}

/// The cache's Email state now, for a save of what's fetched next (#269).
async fn email_base(cache: &CacheHandle, account_id: &str) -> Result<StateBase, JmapError> {
    let state = cache
        .get_state(account_id.to_string(), "Email".to_string())
        .await?;
    Ok(StateBase(state))
}

/// Stamp `account_id` and drop emails in no mailbox, which the cache can't
/// place (every cached email belongs to a mailbox).
pub(crate) fn stamp_and_keep_placed(
    messages: Vec<MessageSummary>,
    account_id: &str,
) -> Vec<MessageSummary> {
    messages
        .into_iter()
        .filter_map(|mut m| {
            if m.mailbox_ids.is_empty() {
                log::warn!("skipping email {} with no mailbox", m.email_id);
                return None;
            }
            m.account_id = account_id.to_string();
            Some(m)
        })
        .collect()
}

/// A conversation from the cache only, oldest first, for instant display.
/// Follow with `load_conversation` to bring it up to date.
pub async fn cached_conversation(
    cache: &CacheHandle,
    account_id: &str,
    thread_id: &str,
    viewed_mailbox_id: &str,
) -> Result<Vec<MessageSummary>, JmapError> {
    cache
        .load_conversation(
            account_id.to_string(),
            thread_id.to_string(),
            viewed_mailbox_id.to_string(),
        )
        .await
        .map_err(JmapError::from)
}

/// A conversation as the server has it, oldest first, across mailboxes.
///
/// Fetches every email of the thread, saves them, removes cached emails of
/// the thread the server no longer has, and returns the result from the
/// cache (so pending local flag changes show). Trash and Junk are left out
/// unless `viewed_mailbox_id` is one of them. A fetch a sync overtook is
/// fetched once more (#269); if a sync overtakes that too, the cache, which
/// those syncs just brought up to date, is the answer.
pub async fn load_conversation(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    thread_id: &str,
    viewed_mailbox_id: &str,
) -> Result<Vec<MessageSummary>, JmapError> {
    for _ in 0..2 {
        let base = email_base(cache, account_id).await?;
        let messages = email::fetch_thread_emails(client, thread_id).await?;
        let messages = stamp_and_keep_placed(messages, account_id);
        let saved = cache
            .save_conversation(
                account_id.to_string(),
                thread_id.to_string(),
                messages,
                base,
            )
            .await?;
        if saved == Saved::Written {
            break;
        }
        log::info!("conversation {thread_id}: a sync landed while it was fetched");
    }
    cached_conversation(cache, account_id, thread_id, viewed_mailbox_id).await
}

/// The emails a flag change on a thread row touches, with their new flags.
///
/// Read state applies to every email of the thread in the mailbox. Starring
/// marks only the newest one; unstarring clears every starred one, so the
/// row's star goes away.
pub fn thread_flag_changes(thread: &ThreadSummary, op: FlagOp) -> Vec<ThreadEmail> {
    let changed = |e: &ThreadEmail| {
        let mut next = e.clone();
        match op {
            FlagOp::SetSeen(read) => next.is_read = read,
            FlagOp::SetFlagged(starred) => next.is_starred = starred,
        }
        (next != *e).then_some(next)
    };
    match op {
        FlagOp::SetFlagged(true) => thread
            .mailbox_emails
            .iter()
            .find(|e| e.email_id == thread.latest.email_id)
            .or(thread.mailbox_emails.first())
            .and_then(changed)
            .into_iter()
            .collect(),
        FlagOp::SetSeen(_) | FlagOp::SetFlagged(false) => {
            thread.mailbox_emails.iter().filter_map(changed).collect()
        }
    }
}

/// Apply a flag change to a thread row's emails: in the cache as a pending
/// op first, then on the server in one request. The cache keeps the new
/// flags on success and reverts them on failure.
pub async fn set_thread_flag(
    client: &JmapClient,
    cache: &CacheHandle,
    thread: &ThreadSummary,
    op: FlagOp,
) -> Result<(), JmapError> {
    let changes = thread_flag_changes(thread, op);
    if changes.is_empty() {
        return Ok(());
    }
    let folders = cache.load_folders(thread.account_id.clone()).await?;
    rights::check_flag(&folders, &thread.mailbox_id, op)?;
    // What the cache knew of the server before the change: its
    // confirmation writes the server's flags only if that's still so (#294).
    let base = email_base(cache, &thread.account_id).await?;
    let pending_op = match op {
        FlagOp::SetSeen(true) => "mark-read",
        FlagOp::SetSeen(false) => "mark-unread",
        FlagOp::SetFlagged(true) => "star",
        FlagOp::SetFlagged(false) => "unstar",
    };
    for change in &changes {
        cache
            .update_flags(
                thread.account_id.clone(),
                change.email_id.clone(),
                store::flags_to_u8(change.is_read, change.is_starred),
                pending_op.to_string(),
            )
            .await?;
    }

    let ops: Vec<(String, FlagOp)> = changes.iter().map(|c| (c.email_id.clone(), op)).collect();
    let result = email::set_flags_batch(client, &ops).await;

    for change in &changes {
        let settled = match &result {
            Ok(()) => {
                cache
                    .clear_pending_op(
                        thread.account_id.clone(),
                        change.email_id.clone(),
                        store::flags_to_u8(change.is_read, change.is_starred),
                        base.clone(),
                    )
                    .await
            }
            Err(_) => {
                cache
                    .revert_pending_op(thread.account_id.clone(), change.email_id.clone())
                    .await
            }
        };
        if let Err(e) = settled {
            log::warn!("settling flag op for {}: {e}", change.email_id);
        }
    }
    result
}

/// Move a thread row's emails out of the mailbox it is listed in, into
/// `to_mailbox_id`, in one request. On success they leave the cache until
/// delta sync brings them back with their new mailbox.
pub async fn move_thread(
    client: &JmapClient,
    cache: &CacheHandle,
    thread: &ThreadSummary,
    to_mailbox_id: &str,
) -> Result<(), JmapError> {
    let folders = cache.load_folders(thread.account_id.clone()).await?;
    let from = &thread.mailbox_id;
    rights::check_move(&folders, from, to_mailbox_id)?;
    let junk = email::JunkTraining::for_move(&folders, from, to_mailbox_id);
    let email_ids: Vec<String> = thread
        .mailbox_emails
        .iter()
        .map(|e| e.email_id.clone())
        .collect();
    email::move_batch(client, &email_ids, from, to_mailbox_id, junk).await?;
    for email_id in email_ids {
        if let Err(e) = cache
            .remove_message(thread.account_id.clone(), email_id.clone())
            .await
        {
            log::warn!("removing moved email {email_id} from cache: {e}");
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "threads_flag_tests.rs"]
mod flag_tests;

#[cfg(test)]
mod tests {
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
}
