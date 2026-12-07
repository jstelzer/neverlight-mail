//! BgResult apply dispatcher — maps background task results to state updates.

use std::sync::atomic::Ordering;

use neverlight_mail_core::models::{PageEnd, ThreadCursor, ThreadEmail, ThreadSummary};

use super::{
    error_indicates_dead_session, App, BgResult, ConversationEmail, Focus, Lane, ListEnd, Phase,
    ThreadsSource,
};

impl App {
    /// Apply a background result to app state.
    pub fn apply(&mut self, result: BgResult) {
        self.check_refresh_watchdog();
        match result {
            BgResult::Folders {
                account_idx,
                lane_epoch,
                result,
            } => self.apply_folders(account_idx, lane_epoch, result),
            BgResult::Threads {
                account_idx,
                lane_epoch,
                folder_idx,
                mailbox_id,
                source,
                result,
            } => self.apply_threads(
                account_idx,
                lane_epoch,
                folder_idx,
                mailbox_id,
                source,
                result,
            ),
            BgResult::MoreThreads {
                account_idx,
                lane_epoch,
                mailbox_id,
                after,
                result,
            } => self.apply_more_threads(account_idx, lane_epoch, mailbox_id, after, result),
            BgResult::Conversation {
                account_id,
                lane_epoch,
                thread_id,
                result,
            } => self.apply_conversation(account_id, lane_epoch, thread_id, result),
            BgResult::FlagOp {
                account_id,
                lane_epoch,
                thread_id,
                rollback,
                result,
            } => self.apply_flag_op(account_id, lane_epoch, thread_id, rollback, result),
            BgResult::MoveOp {
                account_id,
                lane_epoch,
                destination_name,
                thread,
                result,
            } => self.apply_move_op(account_id, lane_epoch, destination_name, thread, result),
            BgResult::SearchResults { lane_epoch, result } => {
                self.apply_search_results(lane_epoch, result)
            }
            BgResult::SendResult(result) => self.apply_send_result(result),
            BgResult::PushStateChanged {
                account_idx,
                watch_generation,
            } => self.apply_push_state_changed(account_idx, watch_generation),
            BgResult::PushEnded {
                account_idx,
                watch_generation,
                error,
            } => self.apply_push_ended(account_idx, watch_generation, error),
            BgResult::PushRetry { account_idx } => self.apply_push_retry(account_idx),
            BgResult::Reconnected {
                account_idx,
                result,
            } => self.apply_reconnected(account_idx, result),
            BgResult::BackfillProgress {
                account_idx,
                mailbox_id,
                position,
                total,
                completed,
            } => self.apply_backfill_progress(account_idx, mailbox_id, position, total, completed),
            BgResult::BackfillComplete { account_idx } => self.apply_backfill_complete(account_idx),
        }
        if self.phase != Phase::Refreshing {
            self.clear_refresh_watchdog();
        }
        self.revalidate_selection();
    }

    fn apply_folders(
        &mut self,
        account_idx: usize,
        lane_epoch: u64,
        result: Result<Vec<neverlight_mail_core::models::Folder>, String>,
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
                acct.folders = folders;
                if !acct.folders.is_empty() {
                    // Activate backfill after initial folder sync
                    if !acct.backfill_active && acct.client.is_some() {
                        acct.backfill_active = true;
                        self.spawn_backfill(account_idx);
                    }
                    self.spawn_load_threads();
                }
            }
            Err(e) => {
                self.phase = Phase::Error;
                self.status = format!("Folder error: {e}");
                log::error!(
                    "Folder sync failed for '{}': {e} — dropping client",
                    self.accounts[account_idx].config.label
                );
                let acct = &mut self.accounts[account_idx];
                acct.last_error = Some(e);
                acct.client = None;
                acct.reconnect_attempts = acct.reconnect_attempts.saturating_add(1);
                self.spawn_reconnect(account_idx);
            }
        }
    }

    /// Whether a list result still matches what is on screen.
    fn list_result_is_current(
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

    fn apply_threads(
        &mut self,
        account_idx: usize,
        lane_epoch: u64,
        folder_idx: usize,
        mailbox_id: String,
        source: ThreadsSource,
        result: Result<(Vec<ThreadSummary>, PageEnd), String>,
    ) {
        if folder_idx != self.selected_folder
            || !self.list_result_is_current(account_idx, lane_epoch, &mailbox_id)
        {
            return;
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
                // Unpause backfill after head sync completes
                if let Some(acct) = self.accounts.get(account_idx) {
                    acct.backfill_pause.store(false, Ordering::Relaxed);
                }
                self.replace_threads(threads, end.into());
                if !self.threads.is_empty() {
                    self.focus = Focus::Messages;
                }
            }
            (ThreadsSource::Synced, Err(e)) => {
                self.phase = Phase::Error;
                self.status = format!("Fetch error: {e}");
                log::error!(
                    "Thread sync failed for '{}': {e} — dropping client",
                    self.accounts[account_idx].config.label
                );
                let acct = &mut self.accounts[account_idx];
                acct.last_error = Some(e);
                acct.client = None;
                acct.reconnect_attempts = acct.reconnect_attempts.saturating_add(1);
                self.spawn_reconnect(account_idx);
            }
        }
    }

    /// Replace the list, keeping the selection on the same thread if it is
    /// still listed.
    fn replace_threads(&mut self, threads: Vec<ThreadSummary>, end: ListEnd) {
        let selected_id = self.selected().map(|t| t.thread_id.clone());
        self.threads = threads;
        self.list_end = end;
        self.selected_thread = selected_id
            .and_then(|id| self.threads.iter().position(|t| t.thread_id == id))
            .unwrap_or(0);
    }

    fn apply_more_threads(
        &mut self,
        account_idx: usize,
        lane_epoch: u64,
        mailbox_id: String,
        after: ThreadCursor,
        result: Result<(Vec<ThreadSummary>, PageEnd), String>,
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
            }
        }
    }

    fn apply_conversation(
        &mut self,
        account_id: String,
        lane_epoch: u64,
        thread_id: String,
        result: Result<Vec<ConversationEmail>, String>,
    ) {
        if lane_epoch != self.lane_epoch(Lane::Message)
            || self.open_thread.as_deref() != Some(thread_id.as_str())
        {
            self.diagnostics.toc_drift_count = self.diagnostics.toc_drift_count.saturating_add(1);
            return;
        }
        match result {
            Ok(emails) => {
                self.phase = Phase::Idle;
                self.show_conversation(emails);
            }
            Err(e) => {
                self.phase = Phase::Error;
                self.status = format!("Conversation error: {e}");
                if self.body_text.is_none() {
                    self.body_text = Some(format!("Error: {e}"));
                }
                if let Some(account_idx) = self.account_idx_by_id(&account_id) {
                    if self.accounts[account_idx].client.is_none()
                        || error_indicates_dead_session(&e)
                    {
                        self.drop_client_and_reconnect(account_idx, "conversation-failed");
                    }
                }
            }
        }
    }

    /// Render a conversation into the body pane, oldest first.
    fn show_conversation(&mut self, emails: Vec<ConversationEmail>) {
        let mut text = String::new();
        for (i, email) in emails.iter().enumerate() {
            if i > 0 {
                text.push_str("\n\n────────────────────────────────────────\n\n");
            }
            let m = &email.summary;
            text.push_str(&format!("From: {}\nDate: {}\n", m.from, m.date));
            if i == 0 {
                text.push_str(&format!("Subject: {}\n", m.subject));
            }
            text.push('\n');
            text.push_str(&email.body);
        }
        let keep_scroll = self.body_text.is_some();
        self.body_text = Some(text);
        if !keep_scroll {
            self.body_scroll = 0;
        }
        self.attachment_info = emails
            .iter()
            .flat_map(|e| &e.attachments)
            .map(|a| (a.filename.clone(), a.mime_type.clone(), a.data.len()))
            .collect();
        self.image_protos.clear();
        self.image_index = 0;
        if let Some(picker) = &self.picker {
            for att in emails.iter().flat_map(|e| &e.attachments) {
                if !att.is_image() {
                    continue;
                }
                let Ok(img) = image::load_from_memory(&att.data) else {
                    continue;
                };
                let proto = picker.new_resize_protocol(img);
                self.image_protos
                    .push(ratatui_image::thread::ThreadProtocol::new(
                        self.img_resize_tx.clone(),
                        Some(proto),
                    ));
            }
        }
        if let Some(first) = emails.first() {
            self.status = format!("{} ({} messages)", first.summary.subject, emails.len());
        }
        self.conversation = emails;
    }

    fn apply_flag_op(
        &mut self,
        account_id: String,
        lane_epoch: u64,
        thread_id: String,
        rollback: Vec<ThreadEmail>,
        result: Result<(), String>,
    ) {
        if lane_epoch != self.account_lane_epoch(&account_id, Lane::Flag) {
            return;
        }
        if let Err(e) = result {
            self.phase = Phase::Error;
            if let Some(thread) = self
                .threads
                .iter_mut()
                .find(|t| t.account_id == account_id && t.thread_id == thread_id)
            {
                thread.apply_flag_changes(&rollback);
            }
            self.status = format!("Flag error: {e}");
            if let Some(account_idx) = self.account_idx_by_id(&account_id) {
                if self.accounts[account_idx].client.is_none() || error_indicates_dead_session(&e) {
                    self.drop_client_and_reconnect(account_idx, "flag-failed");
                }
            }
        }
    }

    fn apply_move_op(
        &mut self,
        account_id: String,
        lane_epoch: u64,
        destination_name: String,
        thread: Box<Option<(usize, ThreadSummary)>>,
        result: Result<(), String>,
    ) {
        if lane_epoch != self.account_lane_epoch(&account_id, Lane::Mutation) {
            return;
        }
        match result {
            Ok(()) => {
                self.phase = Phase::Idle;
                self.status = format!("Moved to {destination_name}.");
            }
            Err(e) => {
                self.phase = Phase::Error;
                // Re-insert the row on failure
                if let Some((idx, thread)) = *thread {
                    let insert_at = idx.min(self.threads.len());
                    self.threads.insert(insert_at, thread);
                }
                self.status = format!("Move error: {e}");
                if let Some(account_idx) = self.account_idx_by_id(&account_id) {
                    if self.accounts[account_idx].client.is_none()
                        || error_indicates_dead_session(&e)
                    {
                        self.drop_client_and_reconnect(account_idx, "move-failed");
                    }
                }
            }
        }
    }

    fn apply_search_results(
        &mut self,
        lane_epoch: u64,
        result: Result<Vec<neverlight_mail_core::models::MessageSummary>, String>,
    ) {
        if lane_epoch != self.lane_epoch(Lane::Search) {
            return;
        }
        match result {
            Ok(mut msgs) => {
                msgs.sort_by_key(|m| std::cmp::Reverse(m.timestamp));
                self.phase = Phase::Idle;
                self.status = format!("Search: {} results", msgs.len());
                self.threads = msgs.into_iter().map(ThreadSummary::single).collect();
                self.list_end = ListEnd::End;
                self.selected_thread = 0;
                self.close_conversation();
            }
            Err(e) => {
                self.phase = Phase::Error;
                self.status = format!("Search error: {e}");
            }
        }
    }

    fn apply_send_result(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.phase = Phase::Idle;
                self.compose = None;
                self.status = "Message sent.".into();
            }
            Err(e) => {
                self.phase = Phase::Error;
                self.status = format!("Send error: {e}");
            }
        }
    }

    fn apply_push_state_changed(&mut self, account_idx: usize, watch_generation: u64) {
        // Stale watcher — ignore events from a superseded push stream.
        if let Some(acct) = self.accounts.get(account_idx) {
            if watch_generation != acct.watch_generation {
                log::debug!(
                    "Ignoring stale PushStateChanged for '{}' (gen {} != current {})",
                    acct.config.label,
                    watch_generation,
                    acct.watch_generation,
                );
                return;
            }
        }
        // Pause backfill during head sync to avoid contention
        if let Some(acct) = self.accounts.get(account_idx) {
            acct.backfill_pause.store(true, Ordering::Relaxed);
        }
        // Refresh the active account: folders (counts), then its threads
        let is_active = account_idx == self.active_account;
        if is_active {
            self.status = "State changed — refreshing…".into();
            self.spawn_load_folders();
        }
    }

    fn apply_push_ended(
        &mut self,
        account_idx: usize,
        watch_generation: u64,
        error: Option<String>,
    ) {
        let Some(acct) = self.accounts.get_mut(account_idx) else {
            return;
        };
        // Stale watcher — a newer watcher has been spawned since this one started.
        if watch_generation != acct.watch_generation {
            log::debug!(
                "Ignoring stale PushEnded for '{}' (gen {} != current {})",
                acct.config.label,
                watch_generation,
                acct.watch_generation,
            );
            return;
        }
        match &error {
            Some(e) => log::warn!("Push ended for '{}': {e}", acct.config.label),
            None => log::info!("Push stream ended for '{}'", acct.config.label),
        }
        acct.last_error = error.or_else(|| Some("Push stream ended".into()));
        // Don't null the API client — push failures don't mean the
        // API is dead. Just re-spawn the watcher after a delay.
        let account_idx_copy = account_idx;
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            let _ = tx.send(BgResult::PushRetry {
                account_idx: account_idx_copy,
            });
        });
    }

    fn apply_push_retry(&mut self, account_idx: usize) {
        if self
            .accounts
            .get(account_idx)
            .and_then(|a| a.client.as_ref())
            .is_some()
        {
            log::info!("Re-spawning push watcher for account {}", account_idx);
            self.spawn_watcher_for(account_idx);
        }
    }

    fn apply_backfill_progress(
        &mut self,
        account_idx: usize,
        mailbox_id: String,
        position: u32,
        total: u32,
        completed: bool,
    ) {
        let Some(acct) = self.accounts.get_mut(account_idx) else {
            return;
        };
        if completed {
            acct.backfill_progress.remove(&mailbox_id);
        } else {
            acct.backfill_progress.insert(mailbox_id, (position, total));
        }
    }

    fn apply_backfill_complete(&mut self, account_idx: usize) {
        log::info!("Backfill complete for account {}", account_idx);
        let Some(acct) = self.accounts.get_mut(account_idx) else {
            return;
        };
        acct.backfill_active = false;
        acct.backfill_progress.clear();
    }

    fn apply_reconnected(
        &mut self,
        account_idx: usize,
        result: Result<neverlight_mail_core::client::JmapClient, String>,
    ) {
        self.reconnect_tasks.remove(&account_idx);
        match result {
            Ok(client) => {
                let Some(acct) = self.accounts.get_mut(account_idx) else {
                    return;
                };
                // If already connected (a prior reconnect won the race), drop
                // this duplicate client silently.
                if acct.client.is_some() {
                    log::debug!(
                        "Ignoring duplicate reconnect for '{}' (already connected)",
                        acct.config.label,
                    );
                    return;
                }
                log::info!(
                    "Reconnected '{}' after {} attempt(s)",
                    acct.config.label,
                    acct.reconnect_attempts,
                );
                acct.client = Some(client);
                acct.reconnect_attempts = 0;
                acct.last_error = None;
                self.spawn_watcher_for(account_idx);
                if account_idx == self.active_account {
                    self.spawn_load_folders();
                }
            }
            Err(e) => {
                let Some(acct) = self.accounts.get_mut(account_idx) else {
                    return;
                };
                acct.last_error = Some(e.clone());
                acct.reconnect_attempts = acct.reconnect_attempts.saturating_add(1);
                log::error!(
                    "Reconnect failed for '{}' (attempt {}): {}",
                    acct.config.label,
                    acct.reconnect_attempts,
                    e,
                );
                self.spawn_reconnect(account_idx);
            }
        }
    }
}
