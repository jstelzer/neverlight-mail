//! The folder list and the thread list: folders and list pages (first and
//! more), each applied only if still current.

use std::sync::atomic::Ordering;

use neverlight_mail_core::error::Failure;
use neverlight_mail_core::models::{PageEnd, ThreadCursor, ThreadSummary};
use neverlight_mail_core::policy::Doing;

use crate::app::{App, Focus, Lane, ListEnd, Phase, ThreadsSource};

impl App {
    pub(super) fn apply_folders(
        &mut self,
        account_idx: usize,
        lane_epoch: u64,
        result: Result<Vec<neverlight_mail_core::models::Folder>, Failure>,
    ) {
        if account_idx != self.active_account || lane_epoch != self.lane_epoch(Lane::Folder) {
            self.diagnostics.toc_drift_count = self.diagnostics.toc_drift_count.saturating_add(1);
            log::debug!(
                "stale-drop lane=folder active_account={} event_account={} expected_epoch={} got_epoch={} drift_count={}",
                self.active_account,
                account_idx,
                self.lane_epoch(Lane::Folder),
                lane_epoch,
                self.diagnostics.toc_drift_count
            );
            return;
        }
        match result {
            Ok(folders) => {
                self.status = format!("{} folders", folders.len());
                self.phase = Phase::Idle;
                let acct = &mut self.accounts[account_idx];
                acct.sync_retry.succeeded();
                acct.folders = folders;
                if acct.folders.is_empty() {
                    self.end_refresh();
                } else {
                    self.spawn_push_pending_drafts(account_idx);
                    self.spawn_drain(account_idx);
                    self.spawn_history_sync(account_idx);
                    self.spawn_check_auto_reply(account_idx);
                    self.spawn_check_masked_email(account_idx);
                    self.spawn_sync_contacts(account_idx);
                    if self.search.is_some() {
                        // No thread list loads under a search: the refresh
                        // ends here, or it would run until the watchdog.
                        self.end_refresh();
                    } else {
                        self.spawn_load_threads();
                    }
                }
            }
            Err(e) => {
                self.phase = Phase::Error;
                self.status = format!("Folder error: {e}");
                log::error!(
                    "Folder sync failed for '{}': {e}",
                    self.accounts[account_idx].config.label
                );
                self.end_refresh();
                self.handle_failure(account_idx, &e, Doing::Sync);
            }
        }
    }

    /// Whether a list result still matches what is on screen.
    pub(super) fn list_result_is_current(
        &mut self,
        account_idx: usize,
        lane_epoch: u64,
        mailbox_id: &str,
    ) -> bool {
        let current = account_idx == self.active_account
            && lane_epoch == self.lane_epoch(Lane::Folder)
            && self.selected_mailbox_id().as_deref() == Some(mailbox_id);
        if !current {
            self.diagnostics.toc_drift_count = self.diagnostics.toc_drift_count.saturating_add(1);
        }
        current
    }

    pub(super) fn apply_threads(
        &mut self,
        account_idx: usize,
        lane_epoch: u64,
        folder_idx: usize,
        mailbox_id: String,
        source: ThreadsSource,
        result: Result<(Vec<ThreadSummary>, PageEnd), Failure>,
    ) {
        if folder_idx != self.selected_folder
            || !self.list_result_is_current(account_idx, lane_epoch, &mailbox_id)
        {
            return;
        }
        // A load sent before the search started (#238): the list is the
        // search's, so the page isn't applied, but a synced one still ends
        // its refresh. The lane isn't cancelled: it also runs the sync.
        if self.search.is_some() {
            match (source, &result) {
                (ThreadsSource::Cached, _) => return,
                (ThreadsSource::Synced, Ok(_)) => {
                    if let Some(acct) = self.accounts.get(account_idx) {
                        acct.backfill_pause.store(false, Ordering::Relaxed);
                    }
                    self.end_refresh();
                    return;
                }
                // Reported below, as any failed sync is.
                (ThreadsSource::Synced, Err(_)) => {}
            }
        }
        match (source, result) {
            (ThreadsSource::Cached, Ok((threads, _))) => {
                // Only fills an empty list; the synced page replaces it.
                if !self.threads.is_empty() || threads.is_empty() {
                    return;
                }
                let name = &self.active().folders[folder_idx].name;
                self.status = format!("{name} — {} cached, syncing…", threads.len());
                self.replace_threads(threads, ListEnd::End);
                self.focus = Focus::Messages;
            }
            (ThreadsSource::Cached, Err(e)) => {
                log::warn!("cached thread list for {mailbox_id}: {e}");
            }
            (ThreadsSource::Synced, Ok((threads, end))) => {
                let name = &self.active().folders[folder_idx].name;
                self.status = format!("{name} — {} conversations", threads.len());
                self.phase = Phase::Idle;
                // Resume history sync now the head is synced
                if let Some(acct) = self.accounts.get(account_idx) {
                    acct.backfill_pause.store(false, Ordering::Relaxed);
                }
                self.replace_threads(threads, end.into());
                if !self.threads.is_empty() {
                    self.focus = Focus::Messages;
                }
                self.end_refresh();
            }
            (ThreadsSource::Synced, Err(e)) => {
                self.phase = Phase::Error;
                self.status = format!("Fetch error: {e}");
                log::error!(
                    "Thread sync failed for '{}': {e}",
                    self.accounts[account_idx].config.label
                );
                self.end_refresh();
                self.handle_failure(account_idx, &e, Doing::Sync);
            }
        }
    }

    /// Replace the list, keeping the selection on the same thread if it is
    /// still listed.
    pub(super) fn replace_threads(&mut self, threads: Vec<ThreadSummary>, end: ListEnd) {
        let selected_id = self.selected().map(|t| t.thread_id.clone());
        self.threads = threads;
        self.list_end = end;
        self.selected_thread = selected_id
            .and_then(|id| self.threads.iter().position(|t| t.thread_id == id))
            .unwrap_or(0);
    }

    pub(super) fn apply_more_threads(
        &mut self,
        account_idx: usize,
        lane_epoch: u64,
        mailbox_id: String,
        after: ThreadCursor,
        result: Result<(Vec<ThreadSummary>, PageEnd), Failure>,
    ) {
        if !self.list_result_is_current(account_idx, lane_epoch, &mailbox_id)
            || self.threads.last().map(|t| t.cursor()) != Some(after)
        {
            return;
        }
        match result {
            Ok((page, end)) => {
                // A thread that got new mail meanwhile can show up again:
                // keep the row already listed.
                let listed: std::collections::HashSet<String> =
                    self.threads.iter().map(|t| t.thread_id.clone()).collect();
                self.threads
                    .extend(page.into_iter().filter(|t| !listed.contains(&t.thread_id)));
                self.list_end = end.into();
                self.status = format!("{} conversations", self.threads.len());
            }
            Err(e) => {
                self.list_end = ListEnd::End;
                self.status = format!("Load more failed: {e}");
                self.handle_failure(account_idx, &e, Doing::Sync);
            }
        }
    }
}
