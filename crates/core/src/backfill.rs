//! Opt-in history sync: extend a mailbox's coverage toward its oldest email.
//!
//! Each batch fetches the next page of older threads below the coverage mark
//! (`before` paging, Phase 5a), the same fetch `threads::threads_page` makes
//! when a list runs past the cache. There is no position state: coverage is
//! the progress, so moves and deletes between batches leave no gaps.
//!
//! Frontends run it only for accounts with `HistorySync::On`: `sync_history`
//! walks every mailbox, or a frontend calls `backfill_batch` itself in
//! `backfill_order`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::engine::client::{JmapClient, JmapError};
use crate::engine::models::{Coverage, CoverageEnd, Folder};
use crate::engine::store::{CacheHandle, Saved};
use crate::engine::threads::{self, THREAD_PAGE_SIZE};

/// What a batch left to do for its mailbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackfillStep {
    /// Coverage moved down; the mailbox may have more.
    Extended,
    /// Nothing more to fetch: the cache reaches the mailbox's oldest email,
    /// or already holds `max_per_mailbox` emails of it.
    Done,
}

/// Mailboxes in the order history sync walks them: Inbox, then Sent, then
/// the rest in folder order.
pub fn backfill_order(folders: &[Folder]) -> Vec<String> {
    let rank = |f: &Folder| match f.role.as_deref() {
        Some("inbox") => 0,
        Some("sent") => 1,
        _ => 2,
    };
    let mut ordered: Vec<&Folder> = folders.iter().collect();
    ordered.sort_by_key(|f| rank(f));
    ordered.into_iter().map(|f| f.mailbox_id.clone()).collect()
}

fn reached_end(coverage: &Coverage) -> bool {
    matches!(
        coverage,
        Coverage::Covered {
            end: CoverageEnd::Reached,
            ..
        }
    )
}

/// Fetch one page of older threads for `mailbox_id`, extending its coverage.
///
/// An uncovered mailbox gets its head page first. `max_per_mailbox` caps how
/// many of the mailbox's emails the cache holds before history sync stops;
/// a page can overshoot it, since pages are whole threads.
pub async fn backfill_batch(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    mailbox_id: &str,
    max_per_mailbox: Option<u32>,
) -> Result<BackfillStep, JmapError> {
    let coverage = cache
        .get_coverage(account_id.to_string(), mailbox_id.to_string())
        .await?;
    if reached_end(&coverage) {
        return Ok(BackfillStep::Done);
    }
    if let Some(max) = max_per_mailbox {
        let cached = cache
            .count_mailbox_emails(account_id.to_string(), mailbox_id.to_string())
            .await?;
        if cached >= max {
            return Ok(BackfillStep::Done);
        }
    }

    let request = threads::next_request(&coverage, None);
    let saved = threads::fetch_page(
        client,
        cache,
        account_id,
        mailbox_id,
        request,
        THREAD_PAGE_SIZE,
    )
    .await?;
    if saved == Saved::Stale {
        // A sync landed meanwhile (#269): nothing saved, so the coverage
        // not moving says nothing about the boundary. Next batch asks again.
        return Ok(BackfillStep::Extended);
    }

    let after = cache
        .get_coverage(account_id.to_string(), mailbox_id.to_string())
        .await?;
    if after == coverage {
        // A full page shared the boundary second; step past it.
        let retry = threads::next_request(&after, Some(request));
        threads::fetch_page(
            client,
            cache,
            account_id,
            mailbox_id,
            retry,
            THREAD_PAGE_SIZE,
        )
        .await?;
    }
    log::debug!("backfill: {mailbox_id} extended to {after:?}");
    Ok(BackfillStep::Extended)
}

/// Wait between batches, so history sync stays in the background.
const BATCH_INTERVAL: Duration = Duration::from_secs(2);

/// Sync history for `mailboxes`, one at a time in the given order (see
/// `backfill_order`), until each is done. A mailbox whose batch fails is
/// left for the next run. While `pause` is set (a head refresh is running),
/// no batch starts.
pub async fn sync_history(
    client: &JmapClient,
    cache: &CacheHandle,
    account_id: &str,
    mailboxes: &[String],
    max_per_mailbox: Option<u32>,
    pause: &AtomicBool,
) {
    for mailbox_id in mailboxes {
        loop {
            while pause.load(Ordering::Relaxed) {
                tokio::time::sleep(BATCH_INTERVAL).await;
            }
            match backfill_batch(client, cache, account_id, mailbox_id, max_per_mailbox).await {
                Ok(BackfillStep::Extended) => tokio::time::sleep(BATCH_INTERVAL).await,
                Ok(BackfillStep::Done) => break,
                Err(e) => {
                    log::warn!("history sync for {mailbox_id} failed: {e}");
                    break;
                }
            }
        }
    }
    log::info!("history sync finished for account {account_id}");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(mailbox_id: &str, role: Option<&str>) -> Folder {
        Folder {
            parent_id: None,
            rights: Default::default(),
            name: mailbox_id.into(),
            path: mailbox_id.into(),
            unread_count: 0,
            total_count: 0,
            mailbox_id: mailbox_id.into(),
            role: role.map(str::to_string),
            sort_order: 0,
        }
    }

    #[test]
    fn inbox_and_sent_go_first_and_the_rest_keep_their_order() {
        let folders = [
            folder("archive", Some("archive")),
            folder("lists", None),
            folder("sent", Some("sent")),
            folder("inbox", Some("inbox")),
            folder("trash", Some("trash")),
        ];
        assert_eq!(
            backfill_order(&folders),
            ["inbox", "sent", "archive", "lists", "trash"]
        );
    }

    #[test]
    fn only_a_mailbox_covered_to_its_end_is_finished() {
        assert!(!reached_end(&Coverage::Uncovered));
        assert!(!reached_end(&Coverage::Covered {
            oldest: None,
            end: CoverageEnd::MoreOnServer,
        }));
        assert!(reached_end(&Coverage::Covered {
            oldest: None,
            end: CoverageEnd::Reached,
        }));
    }
}
