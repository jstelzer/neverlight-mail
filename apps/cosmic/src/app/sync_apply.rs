//! Sync message handlers — extracted from sync.rs handle_sync match arms.

use std::collections::HashSet;
use std::time::Instant;

use cosmic::app::Task;
use futures::future::{AbortHandle, Abortable};
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::models::{CachedPageEnd, Folder, PageEnd, ThreadCursor, ThreadSummary};
use neverlight_mail_core::threads::{self, THREAD_PAGE_SIZE};

use super::sync::{mark_refresh_account_complete, refresh_has_timed_out, REFRESH_STUCK_TIMEOUT};
use super::{AppModel, ConnectionState, ListEnd, ListLoad, Message, Phase, RefreshPhase};

/// How a cache-only page continues: without the server, a page that needs
/// a fetch is where the list ends for now.
fn offline_end(end: CachedPageEnd) -> PageEnd {
    match end {
        CachedPageEnd::More(cursor) => PageEnd::More(cursor),
        CachedPageEnd::NeedsFetch | CachedPageEnd::End => PageEnd::End,
    }
}

impl AppModel {
    /// The selected folder's mailbox in the active account.
    pub(super) fn selected_mailbox(&self) -> Option<String> {
        let acct = self.accounts.get(self.active_account?)?;
        acct.folders
            .get(self.selected_folder?)
            .map(|f| f.mailbox_id.clone())
    }

    /// Rows a first-page load asks for: a page, or as many as are already
    /// listed so a refresh doesn't shrink the list.
    fn first_page_limit(&self) -> u32 {
        THREAD_PAGE_SIZE.max(self.threads.len() as u32)
    }

    /// Replace the list, keeping the selection on the same thread if it is
    /// still listed.
    pub(super) fn replace_threads(&mut self, threads: Vec<ThreadSummary>, end: ListEnd) {
        let selected_id = self
            .selected_thread
            .and_then(|i| self.threads.get(i))
            .map(|t| t.thread_id.clone());
        self.threads = threads;
        self.list_end = end;
        self.selected_thread =
            selected_id.and_then(|id| self.threads.iter().position(|t| t.thread_id == id));
        if self.selected_thread.is_none() {
            self.clear_conversation();
        }
    }

    /// Append the page after `after`, if the list still ends there. A
    /// thread that got new mail meanwhile can come back: keep the listed row.
    pub(super) fn append_threads(
        &mut self,
        after: &ThreadCursor,
        page: Vec<ThreadSummary>,
        end: ListEnd,
    ) {
        if self.threads.last().map(|t| t.cursor()).as_ref() != Some(after) {
            self.stale_apply_drop_count = self.stale_apply_drop_count.saturating_add(1);
            return;
        }
        let listed: HashSet<String> = self.threads.iter().map(|t| t.thread_id.clone()).collect();
        self.threads
            .extend(page.into_iter().filter(|t| !listed.contains(&t.thread_id)));
        self.list_end = end;
        self.status_message = format!("{} conversations", self.threads.len());
    }

    /// Read the first page from the cache for instant display.
    fn cached_first_page_task(&mut self, account_id: String, mailbox_id: String) -> Task<Message> {
        let Some(cache) = self.cache.clone() else {
            return Task::none();
        };
        let epoch = self.folder_epoch;
        let limit = self.first_page_limit();
        if let Some(handle) = self.folder_abort.take() {
            handle.abort();
        }
        let (abort_handle, abort_reg) = AbortHandle::new_pair();
        self.folder_abort = Some(abort_handle);
        cosmic::task::future(async move {
            let load = cache.load_threads(account_id.clone(), mailbox_id.clone(), None, limit);
            match Abortable::new(load, abort_reg).await {
                Ok(result) => Message::ThreadsLoaded {
                    account_id,
                    mailbox_id,
                    load: ListLoad::First,
                    epoch,
                    // A cached page is provisional: the synced page decides
                    // whether there is more.
                    result: result.map(|page| (page.threads, offline_end(page.end))),
                },
                Err(_) => Message::Noop,
            }
        })
    }

    /// Delta sync, then the first page from `threads_page` (which fetches
    /// from the server when the cache runs short).
    fn sync_threads_task(
        &mut self,
        client: JmapClient,
        account_id: String,
        mailbox_id: String,
    ) -> Task<Message> {
        let Some(cache) = self.cache.clone() else {
            self.set_status_error("Cache unavailable".into());
            return Task::none();
        };
        self.message_epoch = self.message_epoch.saturating_add(1);
        let epoch = self.message_epoch;
        let limit = self.first_page_limit();
        if let Some(handle) = self.message_abort.take() {
            handle.abort();
        }
        let (abort_handle, abort_reg) = AbortHandle::new_pair();
        self.message_abort = Some(abort_handle);
        cosmic::task::future(async move {
            let sync = async {
                neverlight_mail_core::sync::sync_email_changes(&client, &cache, &account_id)
                    .await?;
                threads::threads_page(&client, &cache, &account_id, &mailbox_id, None, limit).await
            };
            let Ok(result) = Abortable::new(sync, abort_reg).await else {
                return Message::Noop;
            };
            Message::SyncMessagesComplete {
                account_id,
                mailbox_id,
                epoch,
                result: result
                    .map(|page| (page.threads, page.end))
                    .map_err(|e| e.to_string()),
            }
        })
    }

    pub(super) fn handle_cached_folders_ok(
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
        self.accounts[idx].folders = folders;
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

    pub(super) fn handle_account_connected_ok(
        &mut self,
        account_id: String,
        client: neverlight_mail_core::client::JmapClient,
    ) -> Task<Message> {
        log::info!("handle_account_connected_ok: account={}", account_id);
        let Some(idx) = self.account_index(&account_id) else {
            log::warn!(
                "handle_account_connected_ok: account {} not found in accounts list",
                account_id
            );
            return Task::none();
        };
        self.accounts[idx].client = Some(client.clone());
        self.accounts[idx].conn_state = ConnectionState::Syncing;
        if self.accounts[idx].reconnect_attempts > 0 {
            self.reconnect_count = self.reconnect_count.saturating_add(1);
        }
        self.accounts[idx].reconnect_attempts = 0;
        self.accounts[idx].last_error = None;
        self.clear_error_surface();

        let had_cached_folders = !self.accounts[idx].folders.is_empty();

        if !had_cached_folders {
            self.status_message = format!(
                "{}: Connected. Loading folders...",
                self.accounts[idx].config.label
            );
        } else {
            self.status_message = format!(
                "{}: {} folders (syncing...)",
                self.accounts[idx].config.label,
                self.accounts[idx].folders.len()
            );
        }
        self.phase = Phase::Loading;

        let cache = self.cache.clone();
        let aid = account_id.clone();

        self.refresh_epoch = self.refresh_epoch.saturating_add(1);
        let epoch = self.refresh_epoch;
        cosmic::task::future(async move {
            let result = if let Some(ref cache) = cache {
                neverlight_mail_core::sync::sync_mailboxes(&client, cache, &aid)
                    .await
                    .map_err(|e| e.to_string())
            } else {
                neverlight_mail_core::mailbox::fetch_all(&client)
                    .await
                    .map_err(|e| e.to_string())
            };
            Message::SyncFoldersComplete {
                account_id: aid,
                epoch,
                result,
            }
        })
    }

    pub(super) fn handle_account_connected_err(
        &mut self,
        account_id: String,
        e: String,
    ) -> Task<Message> {
        let Some(idx) = self.account_index(&account_id) else {
            return Task::none();
        };
        self.accounts[idx].conn_state = ConnectionState::Error(e.clone());
        self.accounts[idx].last_error = Some(e.clone());
        self.accounts[idx].reconnect_attempts =
            self.accounts[idx].reconnect_attempts.saturating_add(1);
        log::error!(
            "JMAP connection failed for '{}' (attempt {}): {}",
            self.accounts[idx].config.label,
            self.accounts[idx].reconnect_attempts,
            e,
        );

        let has_folders = !self.accounts[idx].folders.is_empty();
        let label = &self.accounts[idx].config.label;

        if !has_folders && self.setup_model.is_none() && self.accounts.len() == 1 {
            let needs = if neverlight_mail_core::setup::is_oauth_reauth_error(&e) {
                let cfg = &self.accounts[idx].config;
                neverlight_mail_core::config::ConfigNeedsInput::OAuthReauth {
                    account_id: cfg.id.clone(),
                    label: cfg.label.clone(),
                    jmap_url: cfg.jmap_url.clone(),
                    username: cfg.username.clone(),
                    error: e.clone(),
                }
            } else {
                neverlight_mail_core::config::ConfigNeedsInput::FullSetup
            };
            let mut model = neverlight_mail_core::setup::SetupModel::from_config_needs(&needs);
            model.error = Some(format!("Connection failed: {e}"));
            self.setup_model = Some(model);
        }

        if !has_folders {
            self.set_status_error(format!("{}: Connection failed: {}", label, e));
        } else {
            self.status_message = format!(
                "{}: {} folders (offline — {})",
                label,
                self.accounts[idx].folders.len(),
                e
            );
        }

        let delay = self.accounts[idx].reconnect_backoff();
        let aid = account_id.clone();
        log::info!(
            "Scheduling reconnect for '{}' in {}s",
            self.accounts[idx].config.label,
            delay.as_secs(),
        );
        cosmic::task::future(async move {
            tokio::time::sleep(delay).await;
            Message::ForceReconnect(aid)
        })
    }

    pub(super) fn handle_sync_folders_ok(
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
        let mut refresh_completed = false;
        let mut had_pending = false;
        if self.refresh_phase.is_in_flight()
            && mark_refresh_account_complete(
                &mut self.refresh_accounts_outstanding,
                account_id.as_str(),
            )
        {
            had_pending = self.refresh_phase.take_pending();
            self.finish_refresh();
            self.phase = Phase::Idle;
            refresh_completed = true;
        }
        let Some(idx) = self.account_index(&account_id) else {
            if refresh_completed && had_pending {
                return self.dispatch(Message::Refresh);
            }
            return Task::none();
        };
        self.accounts[idx].folders = folders;
        self.accounts[idx].rebuild_folder_map();
        self.accounts[idx].conn_state = ConnectionState::Connected;
        // Activate backfill if not already running
        if !self.accounts[idx].backfill_active && self.accounts[idx].client.is_some() {
            self.accounts[idx].backfill_active = true;
        }
        self.clear_error_surface();
        self.last_refresh_at = Some(Instant::now());
        self.status_message = format!(
            "{}: {} folders",
            self.accounts[idx].config.label,
            self.accounts[idx].folders.len()
        );

        // Auto-select INBOX if this is the active account and no folder selected
        if self.active_account == Some(idx) && self.selected_folder.is_none() {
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
            return fetch_task;
        }

        if refresh_completed && had_pending {
            return self.dispatch(Message::Refresh);
        }
        Task::none()
    }

    pub(super) fn handle_sync_folders_err(
        &mut self,
        account_id: String,
        epoch: u64,
        e: String,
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
            self.accounts[idx].conn_state = ConnectionState::Error(e.clone());
            self.accounts[idx].last_error = Some(e.clone());
            self.accounts[idx].client = None;
            self.accounts[idx].reconnect_attempts =
                self.accounts[idx].reconnect_attempts.saturating_add(1);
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
            log::error!(
                "Folder sync failed for '{}': {} — dropping client",
                label,
                e
            );
            self.set_status_error(self.status_message.clone());

            let delay = self.accounts[idx].reconnect_backoff();
            let aid = account_id.clone();
            tasks.push(cosmic::task::future(async move {
                tokio::time::sleep(delay).await;
                Message::ForceReconnect(aid)
            }));

            if self.refresh_phase.is_in_flight()
                && mark_refresh_account_complete(
                    &mut self.refresh_accounts_outstanding,
                    account_id.as_str(),
                )
            {
                let had_pending = self.refresh_phase.take_pending();
                self.finish_refresh();
                if had_pending {
                    tasks.push(self.dispatch(Message::Refresh));
                }
            }
        }
        if tasks.is_empty() {
            Task::none()
        } else {
            cosmic::task::batch(tasks)
        }
    }

    pub(super) fn handle_sync_messages_ok(
        &mut self,
        account_id: String,
        mailbox_id: String,
        epoch: u64,
        (threads, end): (Vec<ThreadSummary>, PageEnd),
    ) -> Task<Message> {
        if epoch != self.message_epoch {
            self.stale_apply_drop_count = self.stale_apply_drop_count.saturating_add(1);
            return Task::none();
        }
        if self
            .active_account
            .and_then(|i| self.accounts.get(i))
            .map(|a| a.config.id.as_str())
            != Some(account_id.as_str())
            || self.selected_mailbox().as_deref() != Some(mailbox_id.as_str())
            || self.search_phase.is_active()
        {
            self.stale_apply_drop_count = self.stale_apply_drop_count.saturating_add(1);
            return Task::none();
        }
        if let Some(idx) = self.active_account {
            if let Some(acct) = self.accounts.get_mut(idx) {
                acct.conn_state = ConnectionState::Connected;
                // Unpause backfill now that head sync is done
                acct.backfill_pause
                    .store(false, std::sync::atomic::Ordering::Relaxed);
            }
        }
        self.clear_error_surface();
        self.phase = Phase::Idle;
        self.message_abort = None;
        // The synced page supersedes any cached page still loading.
        if let Some(handle) = self.folder_abort.take() {
            handle.abort();
        }
        self.last_sync_at = Some(Instant::now());
        self.status_message = format!("{} conversations (synced)", threads.len());
        self.replace_threads(threads, end.into());

        // Dispatch the deferred pending refresh now that the message sync is done.
        if self.refresh_pending_after_sync {
            self.refresh_pending_after_sync = false;
            return self.dispatch(Message::Refresh);
        }
        Task::none()
    }

    pub(super) fn handle_sync_messages_err(
        &mut self,
        account_id: &str,
        epoch: u64,
        e: &str,
    ) -> Task<Message> {
        if epoch != self.message_epoch {
            self.stale_apply_drop_count = self.stale_apply_drop_count.saturating_add(1);
            return Task::none();
        }
        self.message_abort = None;
        // Clear deferred pending refresh — reconnect will start a fresh sync.
        self.refresh_pending_after_sync = false;
        if let Some(idx) = self.account_index(account_id) {
            let acct = &mut self.accounts[idx];
            acct.conn_state = ConnectionState::Error(e.to_string());
            acct.last_error = Some(e.to_string());
            acct.client = None;
            acct.reconnect_attempts = acct.reconnect_attempts.saturating_add(1);
            let label = &acct.config.label;
            log::error!(
                "Message sync failed for '{}': {} — dropping client",
                label,
                e
            );

            let delay = acct.reconnect_backoff();
            let aid = account_id.to_string();
            self.status_message = format!("Sync failed: {}", e);
            self.set_status_error(self.status_message.clone());
            return cosmic::task::future(async move {
                tokio::time::sleep(delay).await;
                Message::ForceReconnect(aid)
            });
        }
        self.status_message = format!("Sync failed: {}", e);
        log::error!("Message sync failed: {}", e);
        self.set_status_error(self.status_message.clone());
        Task::none()
    }

    pub(super) fn handle_select_folder(
        &mut self,
        acct_idx: usize,
        folder_idx: usize,
    ) -> Task<Message> {
        self.active_account = Some(acct_idx);
        self.selected_folder = Some(folder_idx);
        self.selected_mailbox_id = self
            .accounts
            .get(acct_idx)
            .and_then(|acct| acct.folders.get(folder_idx))
            .map(|f| f.mailbox_id.clone());
        self.selected_folder_evicted = false;
        if let Some(handle) = self.message_abort.take() {
            handle.abort();
        }
        self.folder_epoch = self.folder_epoch.saturating_add(1);
        self.threads.clear();
        self.selected_thread = None;
        self.list_end = ListEnd::End;
        self.clear_conversation();
        self.phase = Phase::Loading;

        let Some(acct) = self.accounts.get(acct_idx) else {
            return Task::none();
        };
        let Some(folder) = acct.folders.get(folder_idx) else {
            return Task::none();
        };
        let mailbox_id = folder.mailbox_id.clone();
        let folder_name = folder.name.clone();
        let aid = acct.config.id.clone();
        let client = acct.client.clone();

        let mut tasks = vec![self.cached_first_page_task(aid.clone(), mailbox_id.clone())];
        if let Some(client) = client {
            if let Some(acct_mut) = self.accounts.get_mut(acct_idx) {
                acct_mut.conn_state = ConnectionState::Syncing;
            }
            self.status_message = format!("Loading {}...", folder_name);
            tasks.push(self.sync_threads_task(client, aid, mailbox_id));
        }
        cosmic::task::batch(tasks)
    }

    /// Load the page after the last row: from the server as needed when
    /// connected, else from the cache.
    pub(super) fn handle_load_more_threads(&mut self) -> Task<Message> {
        let ListEnd::More(after) = self.list_end.clone() else {
            return Task::none();
        };
        let Some(mailbox_id) = self.selected_mailbox() else {
            return Task::none();
        };
        let Some(cache) = self.cache.clone() else {
            return Task::none();
        };
        let account_id = self.active_account_id();
        let client = self.active_client();
        let epoch = self.folder_epoch;
        self.list_end = ListEnd::LoadingMore;
        cosmic::task::future(async move {
            let result = match client {
                Some(client) => threads::threads_page(
                    &client,
                    &cache,
                    &account_id,
                    &mailbox_id,
                    Some(after.clone()),
                    THREAD_PAGE_SIZE,
                )
                .await
                .map(|page| (page.threads, page.end))
                .map_err(|e| e.to_string()),
                None => cache
                    .load_threads(
                        account_id.clone(),
                        mailbox_id.clone(),
                        Some(after.clone()),
                        THREAD_PAGE_SIZE,
                    )
                    .await
                    .map(|page| (page.threads, offline_end(page.end))),
            };
            Message::ThreadsLoaded {
                account_id,
                mailbox_id,
                load: ListLoad::After(after),
                epoch,
                result,
            }
        })
    }

    pub(super) fn handle_refresh(&mut self) -> Task<Message> {
        if self.refresh_phase.is_in_flight() {
            if refresh_has_timed_out(
                self.refresh_started_at,
                self.refresh_phase.is_timeout_reported(),
            ) {
                self.refresh_phase.mark_timeout_reported();
                self.refresh_timeout_count = self.refresh_timeout_count.saturating_add(1);
                self.refresh_stuck_count = self.refresh_stuck_count.saturating_add(1);
                self.finish_refresh();
                self.refresh_accounts_outstanding.clear();
                self.refresh_epoch = self.refresh_epoch.saturating_add(1);
                log::warn!(
                    "Refresh stuck ({}s timeout), force-clearing and restarting",
                    REFRESH_STUCK_TIMEOUT.as_secs()
                );
            } else {
                self.refresh_phase.set_pending();
                self.status_message = "Refresh queued...".into();
                return Task::none();
            }
        }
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
                            .map_err(|e| e.to_string())
                    } else {
                        neverlight_mail_core::mailbox::fetch_all(&client)
                            .await
                            .map_err(|e| e.to_string())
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
            // Pause backfill during head sync to avoid contention
            for acct in &self.accounts {
                acct.backfill_pause
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            self.refresh_phase = RefreshPhase::InFlight {
                pending: false,
                timeout_reported: false,
            };
            self.refresh_started_at = Some(Instant::now());
            self.phase = Phase::Refreshing;
            self.clear_error_surface();
            self.status_message = "Refreshing...".into();
            return cosmic::task::batch(tasks);
        }
        self.finish_refresh();
        self.phase = Phase::Idle;
        Task::none()
    }

    pub(super) fn handle_force_reconnect(&mut self, account_id: &str) -> Task<Message> {
        let Some(idx) = self.account_index(account_id) else {
            return Task::none();
        };
        let acct = &mut self.accounts[idx];
        if matches!(
            acct.conn_state,
            ConnectionState::Connecting | ConnectionState::Syncing
        ) {
            return Task::none();
        }
        if acct.client.is_some() && matches!(acct.conn_state, ConnectionState::Connected) {
            return Task::none();
        }
        acct.client = None;
        acct.conn_state = ConnectionState::Connecting;
        let config = acct.config.clone();
        let aid = account_id.to_string();
        self.status_message = format!("{}: Reconnecting...", acct.config.label);
        super::connect_account(config, aid)
    }
}
