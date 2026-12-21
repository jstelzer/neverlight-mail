//! The thread list: which mailbox is shown, its first page (cache, then
//! server) and the pages after it, and keeping the selection across pages.

use std::collections::HashSet;

use cosmic::app::Task;
use futures::future::{AbortHandle, Abortable};
use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::error::{Failure, JmapError};
use neverlight_mail_core::models::{ThreadCursor, ThreadSummary};
use neverlight_mail_core::threads::{self, THREAD_PAGE_SIZE};

use crate::app::{AppModel, ConnectionState, ListEnd, ListLoad, Message, Phase};

impl AppModel {
    /// The selected folder's mailbox in the active account.
    pub(in crate::app) fn selected_mailbox(&self) -> Option<String> {
        let acct = self.accounts.get(self.active_account?)?;
        acct.folders
            .get(self.selected_folder?)
            .map(|f| f.mailbox_id.clone())
    }

    /// Rows a first-page load asks for: a page, or as many as are already
    /// listed so a refresh doesn't shrink the list.
    pub(super) fn first_page_limit(&self) -> u32 {
        THREAD_PAGE_SIZE.max(self.threads.len() as u32)
    }

    /// Replace the list, keeping the selection on the same thread if it is
    /// still listed.
    pub(in crate::app) fn replace_threads(&mut self, threads: Vec<ThreadSummary>, end: ListEnd) {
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
    pub(in crate::app) fn append_threads(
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
    pub(super) fn cached_first_page_task(
        &mut self,
        account_id: String,
        mailbox_id: String,
    ) -> Task<Message> {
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
                    // Provisional: the synced page decides whether there is more.
                    result: result
                        .map(|page| (page.threads, page.end.offline()))
                        .map_err(|e| Failure::from(JmapError::from(e))),
                },
                Err(_) => Message::Noop,
            }
        })
    }

    /// Delta sync, then the first page from `threads_page` (which fetches
    /// from the server when the cache runs short).
    pub(super) fn sync_threads_task(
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
        let rules = self.rules.looks.watcher();
        cosmic::task::future(async move {
            // The sync and the sorting rules aren't aborted: a sync reports
            // what it found created once, so it's sorted now or never (#339).
            let changes =
                neverlight_mail_core::sync::sync_email_changes(&client, &cache, &account_id).await;
            let sorted = match &changes {
                Ok(changes) => {
                    neverlight_mail_core::rules::sort_created(
                        &client,
                        &cache,
                        &account_id,
                        changes,
                        rules,
                    )
                    .await
                }
                Err(_) => Vec::new(),
            };
            let page = async {
                changes?;
                threads::threads_page(&client, &cache, &account_id, &mailbox_id, None, limit).await
            };
            let Ok(result) = Abortable::new(page, abort_reg).await else {
                return match sorted.is_empty() {
                    true => Message::Noop,
                    false => Message::Rules(crate::app::RulesMsg::Sorted {
                        account_id,
                        result: Ok(sorted),
                    }),
                };
            };
            Message::SyncMessagesComplete {
                account_id,
                mailbox_id,
                epoch,
                sorted,
                result: result
                    .map(|page| (page.threads, page.end))
                    .map_err(Failure::from),
            }
        })
    }

    pub(in crate::app) fn handle_select_folder(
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
    pub(in crate::app) fn handle_load_more_threads(&mut self) -> Task<Message> {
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
                .map_err(Failure::from),
                None => cache
                    .load_threads(
                        account_id.clone(),
                        mailbox_id.clone(),
                        Some(after.clone()),
                        THREAD_PAGE_SIZE,
                    )
                    .await
                    .map(|page| (page.threads, page.end.offline()))
                    .map_err(|e| Failure::from(JmapError::from(e))),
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
}
