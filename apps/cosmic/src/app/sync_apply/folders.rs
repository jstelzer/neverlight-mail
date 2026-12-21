//! Folder results: cached and synced folder lists, choosing INBOX, and the
//! refresh that resyncs every account's folders.

use std::time::Instant;

use cosmic::app::Task;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::models::Folder;
use neverlight_mail_core::policy::{Doing, Finish, REFRESH_STUCK_AFTER, RefreshDecision, Urgency};

use crate::app::sync::mark_refresh_account_complete;
use crate::app::{AppModel, ConnectionState, Message, Phase};

impl AppModel {
    pub(in crate::app) fn handle_cached_folders_ok(
        &mut self,
        account_id: String,
        folders: Vec<Folder>,
    ) -> Task<Message> {
        log::debug!(
            "handle_cached_folders_ok: account={} folders={}",
            account_id,
            folders.len()
        );
        if folders.is_empty() {
            log::debug!("handle_cached_folders_ok: no cached folders, skipping");
            return Task::none();
        }
        let Some(idx) = self.account_index(&account_id) else {
            return Task::none();
        };
        self.accounts[idx].folders = crate::app::rules::without_rules_folder(folders);
        self.accounts[idx].rebuild_folder_map();

        // Auto-select INBOX of first account if nothing selected
        if self.active_account.is_some() {
            return Task::none();
        }
        let Some(fi) = self.accounts[idx]
            .folders
            .iter()
            .position(|f| f.path == "INBOX")
        else {
            return Task::none();
        };
        self.active_account = Some(idx);
        self.selected_folder = Some(fi);
        self.selected_mailbox_id = Some(self.accounts[idx].folders[fi].mailbox_id.clone());
        self.selected_folder_evicted = false;
        let mailbox_id = self.accounts[idx].folders[fi].mailbox_id.clone();
        self.folder_epoch = self.folder_epoch.saturating_add(1);
        self.cached_first_page_task(account_id, mailbox_id)
    }

    pub(in crate::app) fn handle_sync_folders_ok(
        &mut self,
        account_id: String,
        epoch: u64,
        folders: Vec<Folder>,
    ) -> Task<Message> {
        log::debug!(
            "handle_sync_folders_ok: account={} epoch={} folders={}",
            account_id,
            epoch,
            folders.len()
        );
        if epoch != self.refresh_epoch {
            self.stale_apply_drop_count = self.stale_apply_drop_count.saturating_add(1);
            return Task::none();
        }
        if let Some(idx) = self.account_index(&account_id) {
            self.accounts[idx].sync_retry.succeeded();
        }
        let mut refresh_completed = false;
        let mut had_pending = false;
        if self.refresh_gate.running().is_some()
            && mark_refresh_account_complete(
                &mut self.refresh_accounts_outstanding,
                account_id.as_str(),
            )
        {
            had_pending = self.finish_refresh() == Finish::RunQueued;
            self.phase = Phase::Idle;
            refresh_completed = true;
        }
        let Some(idx) = self.account_index(&account_id) else {
            if refresh_completed && had_pending {
                return self.dispatch(Message::Refresh(Urgency::Forced));
            }
            return Task::none();
        };
        let folders = crate::app::rules::without_rules_folder(folders);
        let notice = self.announce_new_mail(idx, &folders);
        self.accounts[idx].folders = folders;
        self.accounts[idx].rebuild_folder_map();
        self.accounts[idx].conn_state = ConnectionState::Connected;
        self.clear_error_surface();
        self.last_refresh_at = Some(Instant::now());
        self.status_message = format!(
            "{}: {} folders",
            self.accounts[idx].config.label,
            self.accounts[idx].folders.len()
        );

        // Auto-select INBOX if this is the active account and no folder selected
        if self.active_account == Some(idx)
            && self.selected_folder.is_none()
            && let Some(fi) = self.accounts[idx]
                .folders
                .iter()
                .position(|f| f.path == "INBOX")
        {
            self.selected_folder = Some(fi);
            self.selected_mailbox_id = Some(self.accounts[idx].folders[fi].mailbox_id.clone());
            self.selected_folder_evicted = false;
        }
        if self.active_account.is_none() {
            self.active_account = Some(idx);
            if let Some(fi) = self.accounts[idx]
                .folders
                .iter()
                .position(|f| f.path == "INBOX")
            {
                self.selected_folder = Some(fi);
                self.selected_mailbox_id = Some(self.accounts[idx].folders[fi].mailbox_id.clone());
                self.selected_folder_evicted = false;
            }
        }
        self.revalidate_selected_folder();

        // If this is the active account, sync the selected folder's messages
        let can_fetch = self.active_account == Some(idx)
            && self.selected_folder.is_some()
            && self
                .selected_folder
                .and_then(|fi| self.accounts[idx].folders.get(fi))
                .is_some()
            && self.accounts[idx].client.is_some();

        if can_fetch {
            let fi = self.selected_folder.expect("checked above");
            let mailbox_id = self.accounts[idx].folders[fi].mailbox_id.clone();
            let client = self.accounts[idx].client.clone().expect("checked above");
            let fetch_task = self.sync_threads_task(client, account_id.clone(), mailbox_id);
            // Defer the pending refresh until after the message sync completes.
            // Dispatching it here would race: the second refresh's SyncFoldersComplete
            // bumps message_epoch and aborts the sync we just started, causing
            // the first SyncMessagesComplete to be dropped as stale.
            if refresh_completed && had_pending {
                self.refresh_pending_after_sync = true;
            }
            return Task::batch([notice, fetch_task]);
        }

        if refresh_completed && had_pending {
            return Task::batch([notice, self.dispatch(Message::Refresh(Urgency::Forced))]);
        }
        notice
    }

    pub(in crate::app) fn handle_sync_folders_err(
        &mut self,
        account_id: String,
        epoch: u64,
        e: Failure,
    ) -> Task<Message> {
        log::error!(
            "handle_sync_folders_err: account={} epoch={} error={}",
            account_id,
            epoch,
            e
        );
        if epoch != self.refresh_epoch {
            self.stale_apply_drop_count = self.stale_apply_drop_count.saturating_add(1);
            return Task::none();
        }
        let mut tasks: Vec<Task<Message>> = Vec::new();
        if let Some(idx) = self.account_index(&account_id) {
            let label = &self.accounts[idx].config.label;
            if self.accounts[idx].folders.is_empty() {
                self.status_message = format!("{}: Failed to load folders: {}", label, e);
            } else {
                self.status_message = format!(
                    "{}: {} folders (sync failed: {})",
                    label,
                    self.accounts[idx].folders.len(),
                    e
                );
            }
            log::error!("Folder sync failed for '{label}': {e}");
            self.set_status_error(self.status_message.clone());
            tasks.push(self.handle_failure(idx, &e, Doing::Sync));

            if self.refresh_gate.running().is_some()
                && mark_refresh_account_complete(
                    &mut self.refresh_accounts_outstanding,
                    account_id.as_str(),
                )
                && self.finish_refresh() == Finish::RunQueued
            {
                tasks.push(self.dispatch(Message::Refresh(Urgency::Forced)));
            }
        }
        if tasks.is_empty() {
            Task::none()
        } else {
            cosmic::task::batch(tasks)
        }
    }

    pub(in crate::app) fn handle_refresh(&mut self, urgency: Urgency) -> Task<Message> {
        let ticket = match self.refresh_gate.request(urgency, Instant::now()) {
            RefreshDecision::Start(ticket) => ticket,
            RefreshDecision::Queued => {
                self.status_message = "Refresh queued...".into();
                return Task::none();
            }
            RefreshDecision::Throttled { .. } => return Task::none(),
            RefreshDecision::Restart { ticket, .. } => {
                // The bumped refresh_epoch below drops its late results.
                self.refresh_stuck_count = self.refresh_stuck_count.saturating_add(1);
                log::warn!(
                    "Refresh stuck ({}s), restarting",
                    REFRESH_STUCK_AFTER.as_secs()
                );
                ticket
            }
        };
        self.refresh_epoch = self.refresh_epoch.saturating_add(1);
        let refresh_epoch = self.refresh_epoch;
        let mut tasks: Vec<Task<Message>> = Vec::new();
        self.refresh_accounts_outstanding.clear();
        for acct in &self.accounts {
            if let Some(client) = &acct.client {
                let client = client.clone();
                let cache = self.cache.clone();
                let aid = acct.config.id.clone();
                self.refresh_accounts_outstanding.insert(aid.clone());
                tasks.push(cosmic::task::future(async move {
                    let result = if let Some(ref cache) = cache {
                        neverlight_mail_core::sync::sync_mailboxes(&client, cache, &aid)
                            .await
                            .map_err(Failure::from)
                    } else {
                        neverlight_mail_core::mailbox::fetch_all(&client)
                            .await
                            .map_err(Failure::from)
                    };
                    Message::SyncFoldersComplete {
                        account_id: aid,
                        epoch: refresh_epoch,
                        result,
                    }
                }));
            }
        }
        if !tasks.is_empty() {
            // Pause history sync during head sync to avoid contention
            for acct in &self.accounts {
                acct.backfill_pause
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            self.phase = Phase::Refreshing;
            self.clear_error_surface();
            self.status_message = "Refreshing...".into();
            tasks.push(cosmic::task::future(async move {
                tokio::time::sleep(REFRESH_STUCK_AFTER).await;
                Message::RefreshWatchdog(ticket)
            }));
            return cosmic::task::batch(tasks);
        }
        self.finish_refresh();
        self.phase = Phase::Idle;
        Task::none()
    }
}
