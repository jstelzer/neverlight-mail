use std::sync::atomic::Ordering;

use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::models::{AttachmentData, MessageSummary, PageEnd};
use neverlight_mail_core::store::CacheHandle;
use neverlight_mail_core::threads::{self, THREAD_PAGE_SIZE};
use neverlight_mail_core::{email, sync};

use super::{App, BgResult, ConversationEmail, Lane, ListEnd, Phase, ThreadsSource};

impl App {
    /// Start the background backfill task for a specific account.
    pub(super) fn spawn_backfill(&mut self, account_idx: usize) {
        // Cancel any existing backfill task for this account
        if let Some(handle) = self.backfill_tasks.remove(&account_idx) {
            handle.abort();
        }

        let acct = &self.accounts[account_idx];
        let client = match &acct.client {
            Some(c) => c.clone(),
            None => return,
        };
        let cache = self.cache.clone();
        let account_id = acct.config.id.clone();
        let max_messages = acct.config.max_messages_per_mailbox;
        let pause = acct.backfill_pause.clone();
        let folder_mailbox_ids: Vec<String> =
            acct.folders.iter().map(|f| f.mailbox_id.clone()).collect();
        let tx = self.bg_tx.clone();
        let page_size = neverlight_mail_core::email::DEFAULT_PAGE_SIZE;

        let handle = tokio::spawn(async move {
            let aid = account_id;
            loop {
                // Wait while paused (head sync in progress)
                while pause.load(Ordering::Relaxed) {
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                }

                // Get incomplete mailboxes from cache
                let incomplete = match cache.list_backfill_progress(aid.clone()).await {
                    Ok(list) => list,
                    Err(e) => {
                        log::warn!("backfill: failed to list progress: {}", e);
                        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
                        continue;
                    }
                };

                // Build work list: incomplete + never-started mailboxes
                let has_progress: std::collections::HashSet<String> =
                    incomplete.iter().map(|p| p.mailbox_id.clone()).collect();
                let mut work: Vec<String> = incomplete.into_iter().map(|p| p.mailbox_id).collect();

                for mid in &folder_mailbox_ids {
                    if !has_progress.contains(mid) {
                        let progress = cache
                            .get_backfill_progress(aid.clone(), mid.clone())
                            .await
                            .ok()
                            .flatten();
                        if progress.is_none() {
                            work.push(mid.clone());
                        }
                    }
                }

                if work.is_empty() {
                    let _ = tx.send(BgResult::BackfillComplete { account_idx });
                    return;
                }

                // Process one batch per mailbox
                for mailbox_id in &work {
                    if pause.load(Ordering::Relaxed) {
                        break;
                    }

                    match neverlight_mail_core::backfill::backfill_batch(
                        &client,
                        &cache,
                        &aid,
                        mailbox_id,
                        page_size,
                        max_messages,
                    )
                    .await
                    {
                        Ok(result) => {
                            let _ = tx.send(BgResult::BackfillProgress {
                                account_idx,
                                mailbox_id: result.mailbox_id,
                                position: result.position,
                                total: result.total,
                                completed: result.completed,
                            });
                        }
                        Err(e) => {
                            log::warn!("backfill: batch failed for mailbox {}: {}", mailbox_id, e);
                        }
                    }

                    // Throttle between mailboxes
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                }
            }
        });
        self.backfill_tasks.insert(account_idx, handle);
    }

    pub(super) fn spawn_load_folders(&mut self) {
        let client = match self.active_client() {
            Some(c) => c,
            None => return,
        };
        let account_idx = self.active_account;
        let lane_epoch = self.start_lane(Lane::Folder);
        self.phase = Phase::Loading;
        let tx = self.bg_tx.clone();
        let cache = self.cache.clone();
        let account_id = self.active_account_id();
        let handle = tokio::spawn(async move {
            let result = neverlight_mail_core::sync::sync_mailboxes(&client, &cache, &account_id)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(BgResult::Folders {
                account_idx,
                lane_epoch,
                result,
            });
        });
        self.register_lane_task(Lane::Folder, handle);
    }

    /// Load the selected folder's thread list: the cached first page at
    /// once, then delta sync and the authoritative first page. A refresh of
    /// the same folder keeps as many rows as are already loaded.
    pub(super) fn spawn_load_threads(&mut self) {
        let acct = &self.accounts[self.active_account];
        let Some(folder) = acct.folders.get(self.selected_folder) else {
            return;
        };
        let mailbox_id = folder.mailbox_id.clone();
        let folder_idx = self.selected_folder;
        let folder_name = folder.name.clone();
        let account_idx = self.active_account;
        let same_folder = self
            .threads
            .first()
            .is_some_and(|t| t.latest.context_mailbox_id == mailbox_id);
        if !same_folder {
            self.threads.clear();
            self.selected_thread = 0;
            self.list_end = ListEnd::End;
            self.close_conversation();
        }
        let limit = THREAD_PAGE_SIZE.max(self.threads.len() as u32);
        let lane_epoch = self.start_lane(Lane::Folder);
        self.phase = if self.threads.is_empty() {
            Phase::Loading
        } else {
            Phase::Refreshing
        };
        if self.phase == Phase::Refreshing {
            self.begin_refresh_watchdog();
        } else {
            self.clear_refresh_watchdog();
        }
        self.status = format!("Loading {folder_name}…");

        let Some(client) = self.active_client() else {
            return;
        };
        let cache = self.cache.clone();
        let account_id = self.active_account_id();
        let tx = self.bg_tx.clone();

        let task_cache = cache.clone();
        let task_account_id = account_id.clone();
        let task_mailbox_id = mailbox_id.clone();
        let task_tx = tx.clone();
        let cache_handle = tokio::spawn(async move {
            let result = task_cache
                .load_threads(task_account_id, task_mailbox_id.clone(), None, limit)
                .await
                .map(|page| (page.threads, PageEnd::End));
            let _ = task_tx.send(BgResult::Threads {
                account_idx,
                lane_epoch,
                folder_idx,
                mailbox_id: task_mailbox_id,
                source: ThreadsSource::Cached,
                result,
            });
        });
        self.register_lane_task(Lane::Folder, cache_handle);

        let sync_handle = tokio::spawn(async move {
            let result = async {
                sync::sync_email_changes(&client, &cache, &account_id).await?;
                threads::threads_page(&client, &cache, &account_id, &mailbox_id, None, limit).await
            }
            .await
            .map(|page| (page.threads, page.end))
            .map_err(|e| e.to_string());
            let _ = tx.send(BgResult::Threads {
                account_idx,
                lane_epoch,
                folder_idx,
                mailbox_id,
                source: ThreadsSource::Synced,
                result,
            });
        });
        self.register_lane_task(Lane::Folder, sync_handle);
    }

    /// Load the next page when the list has more below its last row.
    pub(super) fn spawn_load_more(&mut self) {
        let ListEnd::More(after) = self.list_end.clone() else {
            return;
        };
        let Some(mailbox_id) = self.selected_mailbox_id() else {
            return;
        };
        let Some(client) = self.active_client() else {
            return;
        };
        self.list_end = ListEnd::LoadingMore;
        self.status = "Loading more…".into();
        let account_idx = self.active_account;
        let lane_epoch = self.lane_epoch(Lane::Folder);
        let cache = self.cache.clone();
        let account_id = self.active_account_id();
        let tx = self.bg_tx.clone();
        let handle = tokio::spawn(async move {
            let result = threads::threads_page(
                &client,
                &cache,
                &account_id,
                &mailbox_id,
                Some(after.clone()),
                THREAD_PAGE_SIZE,
            )
            .await
            .map(|page| (page.threads, page.end))
            .map_err(|e| e.to_string());
            let _ = tx.send(BgResult::MoreThreads {
                account_idx,
                lane_epoch,
                mailbox_id,
                after,
                result,
            });
        });
        self.register_lane_task(Lane::Folder, handle);
    }

    /// Open the selected thread's conversation in the body pane: from the
    /// cache first, then as the server has it.
    pub(super) fn spawn_open_conversation(&mut self) {
        let Some((account_idx, thread)) = self.selected_with_account() else {
            return;
        };
        let lane_epoch = self.start_lane(Lane::Message);
        self.phase = Phase::Loading;
        self.status = "Loading conversation…".into();
        self.open_thread = Some(thread.thread_id.clone());

        let Some(client) = self.accounts[account_idx].client.clone() else {
            self.status = "No connection — waiting for reconnect…".into();
            return;
        };
        let cache = self.cache.clone();
        let tx = self.bg_tx.clone();
        let account_id = thread.account_id.clone();
        let thread_id = thread.thread_id.clone();
        let viewed = thread.latest.context_mailbox_id.clone();
        let handle = tokio::spawn(async move {
            let send = |result: Result<Vec<ConversationEmail>, String>| {
                let _ = tx.send(BgResult::Conversation {
                    account_id: account_id.clone(),
                    lane_epoch,
                    thread_id: thread_id.clone(),
                    result,
                });
            };
            if let Ok(cached) =
                threads::cached_conversation(&cache, &account_id, &thread_id, &viewed).await
            {
                if !cached.is_empty() {
                    send(Ok(with_bodies(&client, &cache, cached).await));
                }
            }
            let fresh =
                threads::load_conversation(&client, &cache, &account_id, &thread_id, &viewed)
                    .await
                    .map_err(|e| e.to_string());
            match fresh {
                Ok(messages) => send(Ok(with_bodies(&client, &cache, messages).await)),
                Err(e) => send(Err(e)),
            }
        });
        self.register_lane_task(Lane::Message, handle);
    }
}

/// Bodies for a conversation's emails, from the cache or else the server
/// (saved to the cache). A body that fails to load shows its error.
async fn with_bodies(
    client: &JmapClient,
    cache: &CacheHandle,
    messages: Vec<MessageSummary>,
) -> Vec<ConversationEmail> {
    let mut emails = Vec::with_capacity(messages.len());
    for summary in messages {
        let (body, attachments) = match body_of(client, cache, &summary).await {
            Ok(loaded) => loaded,
            Err(e) => (format!("(body failed to load: {e})"), Vec::new()),
        };
        emails.push(ConversationEmail {
            summary,
            body,
            attachments,
        });
    }
    emails
}

async fn body_of(
    client: &JmapClient,
    cache: &CacheHandle,
    summary: &MessageSummary,
) -> Result<(String, Vec<AttachmentData>), String> {
    let account_id = summary.account_id.clone();
    let email_id = summary.email_id.clone();
    if let Ok(Some((markdown, plain, attachments))) =
        cache.load_body(account_id.clone(), email_id.clone()).await
    {
        return Ok((prefer_plain(plain, markdown), attachments));
    }
    let (markdown, plain, attachments) = email::get_body(client, &email_id)
        .await
        .map_err(|e| e.to_string())?;
    if let Err(e) = cache
        .save_body(
            account_id,
            email_id,
            markdown.clone(),
            plain.clone(),
            attachments.clone(),
        )
        .await
    {
        log::warn!("caching body of {}: {e}", summary.email_id);
    }
    Ok((prefer_plain(plain, markdown), attachments))
}

fn prefer_plain(plain: String, markdown: String) -> String {
    if plain.is_empty() {
        markdown
    } else {
        plain
    }
}
