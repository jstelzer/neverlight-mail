//! Thread list paging and conversations: the calls frontends make.
//!
//! `threads_page` serves pages from the cache and fetches from the server
//! when the cache runs out. Head freshness is delta sync's job
//! (`sync::sync_email_changes`), so a frontend refresh is: sync changes, then
//! `threads_page(after: None)`.

use crate::client::{JmapClient, JmapError};
use crate::email;
use crate::models::{
    CachedPageEnd, Coverage, CoverageEnd, MessageSummary, PageEnd, ThreadCursor, ThreadPage,
    ThreadPageRequest,
};
use crate::store::CacheHandle;

/// Server fetches allowed while filling one page. Each fetch brings in up to
/// `limit` older threads, so one is normally enough; more are needed only
/// when fetched threads were already listed above the cursor.
const MAX_FETCHES_PER_PAGE: usize = 10;

fn cache_err(e: String) -> JmapError {
    JmapError::CacheError(e)
}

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
            .await
            .map_err(cache_err)?;
        let end = match cached.end {
            CachedPageEnd::More(cursor) => PageEnd::More(cursor),
            CachedPageEnd::End => PageEnd::End,
            CachedPageEnd::NeedsFetch => {
                let coverage = cache
                    .get_coverage(account_id.to_string(), mailbox_id.to_string())
                    .await
                    .map_err(cache_err)?;
                let request = next_request(&coverage, last_request);
                fetch_page(client, cache, account_id, mailbox_id, request, limit).await?;
                last_request = Some(request);
                continue;
            }
        };
        return Ok(ThreadPage {
            threads: cached.threads,
            end,
        });
    }
    Err(JmapError::RequestError(format!(
        "thread page for {mailbox_id} still short after {MAX_FETCHES_PER_PAGE} fetches"
    )))
}

/// The server request that extends coverage for a page that ran short.
///
/// If the previous fetch asked for the same boundary, coverage didn't move:
/// at least `limit` threads share the boundary second. Step past that second
/// (strict `before`) so paging makes progress; threads sharing that second
/// beyond the first page of them are skipped.
fn next_request(coverage: &Coverage, last: Option<ThreadPageRequest>) -> ThreadPageRequest {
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

async fn fetch_page(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    mailbox_id: &str,
    request: ThreadPageRequest,
    limit: u32,
) -> Result<(), JmapError> {
    log::debug!("threads_page: fetching {request:?} for {mailbox_id}");
    let mut page = email::fetch_thread_page(client, mailbox_id, request, limit).await?;
    page.messages = stamp_and_keep_placed(page.messages, account_id);
    cache
        .save_thread_page(
            account_id.to_string(),
            mailbox_id.to_string(),
            request,
            page,
        )
        .await
        .map_err(cache_err)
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
        .map_err(cache_err)
}

/// A conversation as the server has it, oldest first, across mailboxes.
///
/// Fetches every email of the thread, saves them, removes cached emails of
/// the thread the server no longer has, and returns the result from the
/// cache (so pending local flag changes show). Trash and Junk are left out
/// unless `viewed_mailbox_id` is one of them.
pub async fn load_conversation(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    thread_id: &str,
    viewed_mailbox_id: &str,
) -> Result<Vec<MessageSummary>, JmapError> {
    let messages = email::fetch_thread_emails(client, thread_id, viewed_mailbox_id).await?;
    let messages = stamp_and_keep_placed(messages, account_id);
    cache
        .save_conversation(account_id.to_string(), thread_id.to_string(), messages)
        .await
        .map_err(cache_err)?;
    cached_conversation(cache, account_id, thread_id, viewed_mailbox_id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::CoverageMark;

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
            date: String::new(),
            is_read: false,
            is_starred: false,
            has_attachments: false,
            thread_id: Some("t".into()),
            mailbox_ids: Vec::new(),
            context_mailbox_id: String::new(),
            timestamp: 0,
            message_id: String::new(),
            in_reply_to: None,
            reply_to: None,
            thread_depth: 0,
        }
    }
}
