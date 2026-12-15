use neverlight_mail_core::backfill::BackfillStep;
use neverlight_mail_core::config::HistorySync;
use neverlight_mail_core::error::JmapError;
use neverlight_mail_core::models::{MessageSummary, ThreadCursor, ThreadSummary};
use neverlight_mail_core::search::{SearchOrder, SearchQuery};
use neverlight_mail_core::store::CacheHandle;
use neverlight_mail_core::{FlagOp, backfill, email, mailbox, rights, submit, sync, threads};

use neverlight_mail_core::reply::{self, Original, Own, ReplyScope};

use super::ffi::{self, FfiError};
use super::types::{FfiBodyResult, FfiFolderList, FfiJmapSession, FfiMessageList, FfiThreadList};

fn flag_op(flag: &str, value: bool) -> Result<FlagOp, FfiError> {
    match flag {
        "seen" => Ok(FlagOp::SetSeen(value)),
        "flagged" => Ok(FlagOp::SetFlagged(value)),
        _ => Err(format!("Unknown flag: {flag}").into()),
    }
}

impl FfiJmapSession {
    pub async fn fetch_folders(&self) -> Result<FfiFolderList, FfiError> {
        if let Some(cache) = &self.cache {
            let folders = sync::sync_mailboxes(&self.client, cache, &self.account_id).await?;
            return Ok(FfiFolderList::new(folders));
        }

        let folders = mailbox::fetch_all(&self.client).await?;
        Ok(FfiFolderList::new(folders))
    }

    pub(super) fn cache(&self) -> Result<&CacheHandle, FfiError> {
        self.cache
            .as_ref()
            .ok_or_else(|| "Cache not available".into())
    }

    /// Bring the cache up to date with the server's email changes, account-wide.
    pub async fn sync_email_changes(&self) -> Result<(), FfiError> {
        sync::sync_email_changes(&self.client, self.cache()?, &self.account_id).await?;
        Ok(())
    }

    /// The first page of a mailbox's thread list, fetched from the server as
    /// needed. Call `sync_email_changes` first so the head is fresh.
    pub async fn threads_first_page(
        &self,
        mailbox_id: String,
        limit: u32,
    ) -> Result<FfiThreadList, FfiError> {
        self.threads_page(mailbox_id, None, limit).await
    }

    /// The page after the row with this latest timestamp and thread ID.
    pub async fn threads_page_after(
        &self,
        mailbox_id: String,
        after_timestamp: i64,
        after_thread_id: String,
    ) -> Result<FfiThreadList, FfiError> {
        let after = ThreadCursor {
            latest_ts: after_timestamp,
            thread_id: after_thread_id,
        };
        self.threads_page(mailbox_id, Some(after), threads::THREAD_PAGE_SIZE)
            .await
    }

    async fn threads_page(
        &self,
        mailbox_id: String,
        after: Option<ThreadCursor>,
        limit: u32,
    ) -> Result<FfiThreadList, FfiError> {
        let page = threads::threads_page(
            &self.client,
            self.cache()?,
            &self.account_id,
            &mailbox_id,
            after,
            limit,
        )
        .await?;
        Ok(FfiThreadList::new(page.threads, page.end))
    }

    /// The first page from the cache only, for instant display.
    pub async fn cached_threads(
        &self,
        mailbox_id: String,
        limit: u32,
    ) -> Result<FfiThreadList, FfiError> {
        let page = self
            .cache()?
            .load_threads(self.account_id.clone(), mailbox_id, None, limit)
            .await?;
        Ok(FfiThreadList::new(page.threads, page.end.offline()))
    }

    /// A conversation from the cache, oldest first.
    pub async fn cached_conversation(
        &self,
        thread_id: String,
        mailbox_id: String,
    ) -> Result<FfiMessageList, FfiError> {
        let messages =
            threads::cached_conversation(self.cache()?, &self.account_id, &thread_id, &mailbox_id)
                .await?;
        Ok(FfiMessageList::new(messages, mailbox_id))
    }

    /// A conversation as the server has it (saved to the cache), oldest first.
    pub async fn load_conversation(
        &self,
        thread_id: String,
        mailbox_id: String,
    ) -> Result<FfiMessageList, FfiError> {
        let messages = threads::load_conversation(
            &self.client,
            self.cache()?,
            &self.account_id,
            &thread_id,
            &mailbox_id,
        )
        .await?;
        Ok(FfiMessageList::new(messages, mailbox_id))
    }

    /// The row's current state from the cache. A row the cache doesn't hold
    /// (a search hit) stands for its one email.
    async fn thread_row(
        &self,
        mailbox_id: &str,
        thread_id: &str,
    ) -> Result<Option<ThreadSummary>, FfiError> {
        self.cache()?
            .load_thread_row(
                self.account_id.clone(),
                mailbox_id.to_string(),
                thread_id.to_string(),
            )
            .await
            .map_err(FfiError::from)
    }

    /// Set a flag on a thread row: read state on all its emails in the
    /// mailbox, a star on the newest, an unstar on every starred one.
    pub async fn set_thread_flag(
        &self,
        mailbox_id: String,
        thread_id: String,
        latest_email_id: String,
        flag: String,
        value: bool,
    ) -> Result<(), FfiError> {
        let op = flag_op(&flag, value)?;
        let Some(row) = self.thread_row(&mailbox_id, &thread_id).await? else {
            return email::set_flags_batch(&self.client, &[(latest_email_id, op)])
                .await
                .map_err(FfiError::from);
        };
        threads::set_thread_flag(&self.client, self.cache()?, &row, op)
            .await
            .map_err(FfiError::from)
    }

    /// Move a thread row's emails in `mailbox_id` to `dest_mailbox_id`.
    pub async fn move_thread(
        &self,
        mailbox_id: String,
        thread_id: String,
        latest_email_id: String,
        dest_mailbox_id: String,
    ) -> Result<(), FfiError> {
        let Some(row) = self.thread_row(&mailbox_id, &thread_id).await? else {
            // Not cached as a row: move the one email, under the same rules
            // as a thread move (rights, #103; spam training, #104).
            let folders = self.cache()?.load_folders(self.account_id.clone()).await?;
            rights::check_move(&folders, &mailbox_id, &dest_mailbox_id).map_err(JmapError::from)?;
            let junk = email::JunkTraining::for_move(&folders, &mailbox_id, &dest_mailbox_id);
            return email::move_batch(
                &self.client,
                &[latest_email_id],
                &mailbox_id,
                &dest_mailbox_id,
                junk,
            )
            .await
            .map_err(FfiError::from);
        };
        threads::move_thread(&self.client, self.cache()?, &row, &dest_mailbox_id)
            .await
            .map_err(FfiError::from)
    }

    pub async fn fetch_body(&self, email_id: String) -> Result<FfiBodyResult, FfiError> {
        let (body_markdown, body_plain, attachments) =
            email::get_body(&self.client, &email_id).await?;

        if let Some(cache) = &self.cache {
            let _ = cache
                .save_body(
                    self.account_id.clone(),
                    email_id,
                    body_markdown.clone(),
                    body_plain.clone(),
                    attachments.clone(),
                )
                .await;
        }

        Ok(FfiBodyResult::new(body_markdown, body_plain, attachments))
    }

    pub async fn load_cached_folders(&self) -> Result<FfiFolderList, FfiError> {
        let folders = self.cache()?.load_folders(self.account_id.clone()).await?;
        Ok(FfiFolderList::new(folders))
    }

    /// The server's search for `query`, in #222's language; `in:` names one
    /// of the account's folders (the cached ones, else the server's).
    pub async fn search(&self, query: String) -> Result<FfiMessageList, FfiError> {
        let query = SearchQuery::parse(&query);
        if query.is_empty() {
            return Ok(FfiMessageList::new(Vec::new(), String::new()));
        }
        let folders = match &self.cache {
            Some(cache) => cache.load_folders(self.account_id.clone()).await?,
            None => mailbox::fetch_all(&self.client).await?,
        };
        let filter = query.jmap_filter(&folders)?;
        // One hit per thread, newest first; snippets and paging reach Swift
        // in #222's step 6.
        let start = email::SearchFrom::Start(SearchOrder::Newest);
        let page = email::search(&self.client, &filter, &start, 200).await?;
        let results = page
            .hits
            .into_iter()
            .map(|hit| MessageSummary {
                account_id: self.account_id.clone(),
                ..hit.email
            })
            .collect();
        Ok(FfiMessageList::new(results, String::new()))
    }

    pub fn sender_address(&self) -> String {
        self.email_address.clone()
    }

    pub fn sender_choices(&self) -> Vec<String> {
        self.sender_choices.clone()
    }

    /// From addresses in the order to offer them; the first is a new
    /// message's From (#152): the ones last sent from, then Send as, then the
    /// server's identities (`submit::ordered_senders`). Without the cache, or
    /// if it can't be read, the order without history.
    pub async fn ordered_senders(&self) -> Result<super::types::FfiSenders, FfiError> {
        let sent_from = match &self.cache {
            // A cache that can't be read only loses the ordering.
            Some(cache) => cache
                .sent_from(self.account_id.clone())
                .await
                .unwrap_or_default(),
            None => Vec::new(),
        };
        Ok(super::types::FfiSenders::new(submit::ordered_senders(
            &sent_from,
            &self.configured_from,
            &self.identities,
            &self.client.signed_in_as(),
        )))
    }

    /// The address to reply from given the original's recipients: the first
    /// one an identity allows, else empty (use the default sender).
    pub fn reply_sender(&self, recipients: String) -> String {
        submit::reply_sender(&self.identities, &recipients).unwrap_or_default()
    }

    /// Who a reply to the original (its address lists) goes to. Yours are
    /// the From choices and whatever an identity allows.
    pub fn reply_recipients(
        &self,
        from: String,
        to: String,
        cc: String,
        reply_to: String,
        scope: ffi::FfiReplyScope,
    ) -> ffi::FfiReplyRecipients {
        let scope = match scope {
            ffi::FfiReplyScope::Sender => ReplyScope::Sender,
            ffi::FfiReplyScope::All => ReplyScope::All,
        };
        let original = Original {
            from: &from,
            to: &to,
            cc: &cc,
            reply_to: Some(reply_to.as_str()),
        };
        let own = Own {
            configured: &self.sender_choices,
            identities: &self.identities,
        };
        let r = reply::recipients(original, scope, own);
        ffi::FfiReplyRecipients { to: r.to, cc: r.cc }
    }

    /// The next push change's types, or "" after five quiet minutes. Fails
    /// when push stops: Reconnect (the stream was refused) or Failed (no
    /// push: poll). The next call watches again.
    pub async fn wait_for_changes(&self) -> Result<String, FfiError> {
        use super::push::{PushEvent, spawn_watch, stop_error};
        let mut slot = self.push_rx.lock().await;
        let rx = slot.get_or_insert_with(|| spawn_watch(self.client.clone()));
        match tokio::time::timeout(std::time::Duration::from_secs(300), rx.recv()).await {
            Ok(Some(PushEvent::Changed(types))) => Ok(types),
            Ok(Some(PushEvent::Stopped(stop))) => {
                *slot = None;
                Err(stop_error(stop))
            }
            Ok(None) => {
                *slot = None;
                Err("Push listener stopped".into())
            }
            Err(_timeout) => Ok(String::new()),
        }
    }

    /// The folders to sync history for, Inbox and Sent first. Empty unless
    /// the account opts in (`history_sync`).
    pub async fn history_sync_folders(&self) -> Result<FfiFolderList, FfiError> {
        if self.history_sync.is_off() {
            return Ok(FfiFolderList::new(Vec::new()));
        }
        let folders = self.cache()?.load_folders(self.account_id.clone()).await?;
        let order = backfill::backfill_order(&folders);
        let ordered = order
            .iter()
            .filter_map(|id| folders.iter().find(|f| &f.mailbox_id == id).cloned())
            .collect();
        Ok(FfiFolderList::new(ordered))
    }

    /// One history sync batch for `mailbox_id`: the next page of older
    /// threads below its coverage.
    pub async fn backfill_batch(
        &self,
        mailbox_id: String,
    ) -> Result<super::ffi::FfiBackfillStep, FfiError> {
        use super::ffi::FfiBackfillStep;
        let HistorySync::On { max_per_mailbox } = self.history_sync else {
            return Ok(FfiBackfillStep::Done);
        };
        let step = backfill::backfill_batch(
            &self.client,
            self.cache()?,
            &self.account_id,
            &mailbox_id,
            max_per_mailbox,
        )
        .await?;
        Ok(match step {
            BackfillStep::Extended => FfiBackfillStep::Extended,
            BackfillStep::Done => FfiBackfillStep::Done,
        })
    }
}
