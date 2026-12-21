use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::config::HistorySync;
use neverlight_mail_core::error::{Failure, JmapError, Recovery};
use neverlight_mail_core::models::{AttachmentData, MessageSummary, PageEnd};
use neverlight_mail_core::store::CacheHandle;
use neverlight_mail_core::threads::{self, THREAD_PAGE_SIZE};
use neverlight_mail_core::{backfill, email, rules, sync};

use super::rules::RulesResult;
use super::{App, BgResult, ConversationEmail, Lane, ListEnd, Phase, ThreadsSource};

impl App {
    /// Start history sync for an account that opts in (`history_sync`),
    /// unless it is already running. A finished run starts again: mailboxes
    /// already synced finish at once, and failed ones get another try.
    pub(super) fn spawn_history_sync(&mut self, account_idx: usize) {
        let acct = &self.accounts[account_idx];
        let HistorySync::On { max_per_mailbox } = acct.config.history_sync else {
            return;
        };
        let Some(client) = acct.client.clone() else {
            return;
        };
        if self
            .backfill_tasks
            .get(&account_idx)
            .is_some_and(|h| !h.is_finished())
        {
            return;
        }
        let cache = self.cache.clone();
        let account_id = acct.config.id.clone();
        let pause = acct.backfill_pause.clone();
        let mailboxes = backfill::backfill_order(&acct.folders);
        let handle = tokio::spawn(async move {
            backfill::sync_history(
                &client,
                &cache,
                &account_id,
                &mailboxes,
                max_per_mailbox,
                &pause,
            )
            .await;
        });
        self.backfill_tasks.insert(account_idx, handle);
    }

    pub(super) fn spawn_load_folders(&mut self) {
        let Some(client) = self.active_client() else {
            self.end_refresh();
            return;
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
                .map_err(Failure::from);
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
        // Search results stay until the user leaves them (a refresh
        // reloads the folder underneath only once they do).
        if self.search.is_some() {
            return;
        }
        if self.in_outbox() {
            self.open_outbox();
            return;
        }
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
            .is_some_and(|t| t.mailbox_id == mailbox_id);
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
        self.status = format!("Loading {folder_name}…");

        let Some(client) = self.active_client() else {
            return;
        };
        let cache = self.cache.clone();
        let account_id = self.active_account_id();
        let tx = self.bg_tx.clone();
        let task_mailbox_id = mailbox_id.clone();
        let cache_handle = tokio::spawn(async move {
            let result = cache
                .load_threads(account_id, task_mailbox_id.clone(), None, limit)
                .await
                .map(|page| (page.threads, PageEnd::End))
                .map_err(|e| Failure::from(JmapError::from(e)));
            let _ = tx.send(BgResult::Threads {
                account_idx,
                lane_epoch,
                folder_idx,
                mailbox_id: task_mailbox_id,
                source: ThreadsSource::Cached,
                result,
            });
        });
        self.register_lane_task(Lane::Folder, cache_handle);
        self.spawn_synced_page(client, lane_epoch, mailbox_id, limit);
    }

    /// A refresh under a search (#248): the list stays the search's, but
    /// new mail still reaches the cache. The selected folder syncs as
    /// `spawn_load_threads` does; `apply_threads` drops the page and ends
    /// the refresh. With nothing to sync, the refresh ends here.
    pub(super) fn spawn_sync_under_search(&mut self) {
        let (Some(mailbox_id), Some(client)) = (self.selected_mailbox_id(), self.active_client())
        else {
            self.end_refresh();
            return;
        };
        let lane_epoch = self.start_lane(Lane::Folder);
        self.spawn_synced_page(client, lane_epoch, mailbox_id, THREAD_PAGE_SIZE);
    }

    /// Delta sync for the active account, then the selected folder's first
    /// `limit` threads, sent as `ThreadsSource::Synced`.
    fn spawn_synced_page(
        &mut self,
        client: JmapClient,
        lane_epoch: u64,
        mailbox_id: String,
        limit: u32,
    ) {
        let account_idx = self.active_account;
        let folder_idx = self.selected_folder;
        let cache = self.cache.clone();
        let account_id = self.active_account_id();
        let tx = self.bg_tx.clone();
        // The sync and its sort run in a task of their own: the lane may
        // abort the page, but a sync reports what it created only once.
        let sorting = {
            let (client, cache, account_id) = (client.clone(), cache.clone(), account_id.clone());
            let (tx, watcher) = (tx.clone(), self.rules_watcher());
            tokio::spawn(async move {
                let changes = sync::sync_email_changes(&client, &cache, &account_id)
                    .await
                    .map_err(Failure::from)?;
                let lines =
                    rules::sort_created(&client, &cache, &account_id, &changes, watcher).await;
                if !lines.is_empty() {
                    let _ = tx.send(BgResult::Rules(RulesResult::Sorted {
                        account_id,
                        result: Ok(lines),
                    }));
                }
                Ok::<(), Failure>(())
            })
        };
        let sync_handle = tokio::spawn(async move {
            let result = match sorting.await {
                Ok(Ok(())) => {
                    threads::threads_page(&client, &cache, &account_id, &mailbox_id, None, limit)
                        .await
                        .map(|page| (page.threads, page.end))
                        .map_err(Failure::from)
                }
                Ok(Err(e)) => Err(e),
                Err(e) => Err(Failure {
                    recovery: Recovery::Permanent,
                    message: format!("The sync stopped: {e}"),
                }),
            };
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
            .map_err(Failure::from);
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
        // Another conversation: the last one's trusted original stops.
        if self.open_thread.as_deref() != Some(thread.thread_id.as_str()) {
            self.close_trusted_original();
        }
        self.open_thread = Some(thread.thread_id.clone());
        self.start_mark_read(&thread);

        let Some(client) = self.accounts[account_idx].client.clone() else {
            self.status = "No connection — waiting for reconnect…".into();
            return;
        };
        let cache = self.cache.clone();
        let tx = self.bg_tx.clone();
        let account_id = thread.account_id.clone();
        let thread_id = thread.thread_id.clone();
        let viewed = thread.mailbox_id.clone();
        let handle = tokio::spawn(async move {
            let send = |result: Result<Vec<ConversationEmail>, Failure>| {
                let _ = tx.send(BgResult::Conversation {
                    account_id: account_id.clone(),
                    lane_epoch,
                    thread_id: thread_id.clone(),
                    result,
                });
            };
            if let Ok(cached) =
                threads::cached_conversation(&cache, &account_id, &thread_id, &viewed).await
                && !cached.is_empty()
            {
                send(Ok(with_bodies(&client, &cache, cached).await));
            }
            let fresh =
                threads::load_conversation(&client, &cache, &account_id, &thread_id, &viewed)
                    .await
                    .map_err(Failure::from);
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
    if plain.is_empty() { markdown } else { plain }
}
