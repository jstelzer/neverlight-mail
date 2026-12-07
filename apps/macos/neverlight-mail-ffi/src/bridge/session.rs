use neverlight_mail_core::address::{self, Recipient};
use neverlight_mail_core::backfill::BackfillStep;
use neverlight_mail_core::config::HistorySync;
use neverlight_mail_core::models::{CachedPageEnd, PageEnd, ThreadCursor, ThreadSummary};
use neverlight_mail_core::store::CacheHandle;
use neverlight_mail_core::{backfill, email, mailbox, submit, sync, threads, FlagOp};

use super::types::{
    FfiBodyResult, FfiFolderList, FfiJmapSession, FfiMessageList, FfiOutgoingAttachments,
    FfiThreadList,
};

/// How a cache-only page continues: without the server, a page that needs a
/// fetch is where the list ends for now.
fn offline_end(end: CachedPageEnd) -> PageEnd {
    match end {
        CachedPageEnd::More(cursor) => PageEnd::More(cursor),
        CachedPageEnd::NeedsFetch | CachedPageEnd::End => PageEnd::End,
    }
}

fn flag_op(flag: &str, value: bool) -> Result<FlagOp, String> {
    match flag {
        "seen" => Ok(FlagOp::SetSeen(value)),
        "flagged" => Ok(FlagOp::SetFlagged(value)),
        _ => Err(format!("Unknown flag: {flag}")),
    }
}

struct SendSetup<'a> {
    identity_id: String,
    from: String,
    drafts: &'a str,
    sent: &'a str,
    to_addrs: Vec<Recipient>,
}

impl FfiJmapSession {
    /// `from` is the address to send as; empty means the session's default.
    /// Some identity must allow it: exactly, or by a `*@domain` identity.
    fn prepare_send(&self, from: &str, to: &str) -> Result<SendSetup<'_>, String> {
        let from = match from.trim() {
            "" => self.email_address.as_str(),
            chosen => chosen,
        };
        if from.is_empty() {
            return Err(
                "No sender address: add one to the account, or an identity on the server".into(),
            );
        }
        let identity_id = submit::identity_permitting(&self.identities, from)
            .ok_or_else(|| format!("No sending identity on the server allows {from}"))?
            .id
            .clone();
        let drafts = self.drafts_mailbox_id.as_deref().unwrap_or("");
        let sent = self.sent_mailbox_id.as_deref().unwrap_or("");
        let to_addrs = address::parse_address_list(to).map_err(|e| format!("To: {e}"))?;
        if to_addrs.is_empty() {
            return Err("No recipients".into());
        }
        Ok(SendSetup {
            identity_id,
            from: from.to_string(),
            drafts,
            sent,
            to_addrs,
        })
    }

    pub async fn fetch_folders(&self) -> Result<FfiFolderList, String> {
        if let Some(cache) = &self.cache {
            let folders = sync::sync_mailboxes(&self.client, cache, &self.account_id)
                .await
                .map_err(|e| e.to_string())?;
            return Ok(FfiFolderList::new(folders));
        }

        let folders = mailbox::fetch_all(&self.client)
            .await
            .map_err(|e| e.to_string())?;
        Ok(FfiFolderList::new(folders))
    }

    fn cache(&self) -> Result<&CacheHandle, String> {
        self.cache
            .as_ref()
            .ok_or_else(|| "Cache not available".to_string())
    }

    /// Bring the cache up to date with the server's email changes, account-wide.
    pub async fn sync_email_changes(&self) -> Result<(), String> {
        sync::sync_email_changes(&self.client, self.cache()?, &self.account_id)
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// The first page of a mailbox's thread list, fetched from the server as
    /// needed. Call `sync_email_changes` first so the head is fresh.
    pub async fn threads_first_page(
        &self,
        mailbox_id: String,
        limit: u32,
    ) -> Result<FfiThreadList, String> {
        self.threads_page(mailbox_id, None, limit).await
    }

    /// The page after the row with this latest timestamp and thread ID.
    pub async fn threads_page_after(
        &self,
        mailbox_id: String,
        after_timestamp: i64,
        after_thread_id: String,
    ) -> Result<FfiThreadList, String> {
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
    ) -> Result<FfiThreadList, String> {
        let page = threads::threads_page(
            &self.client,
            self.cache()?,
            &self.account_id,
            &mailbox_id,
            after,
            limit,
        )
        .await
        .map_err(|e| e.to_string())?;
        Ok(FfiThreadList::new(page.threads, page.end))
    }

    /// The first page from the cache only, for instant display.
    pub async fn cached_threads(
        &self,
        mailbox_id: String,
        limit: u32,
    ) -> Result<FfiThreadList, String> {
        let page = self
            .cache()?
            .load_threads(self.account_id.clone(), mailbox_id, None, limit)
            .await?;
        Ok(FfiThreadList::new(page.threads, offline_end(page.end)))
    }

    /// A conversation from the cache, oldest first.
    pub async fn cached_conversation(
        &self,
        thread_id: String,
        mailbox_id: String,
    ) -> Result<FfiMessageList, String> {
        let messages =
            threads::cached_conversation(self.cache()?, &self.account_id, &thread_id, &mailbox_id)
                .await
                .map_err(|e| e.to_string())?;
        Ok(FfiMessageList::new(messages))
    }

    /// A conversation as the server has it (saved to the cache), oldest first.
    pub async fn load_conversation(
        &self,
        thread_id: String,
        mailbox_id: String,
    ) -> Result<FfiMessageList, String> {
        let messages = threads::load_conversation(
            &self.client,
            self.cache()?,
            &self.account_id,
            &thread_id,
            &mailbox_id,
        )
        .await
        .map_err(|e| e.to_string())?;
        Ok(FfiMessageList::new(messages))
    }

    /// The row's current state from the cache. A row the cache doesn't hold
    /// (a search hit) stands for its one email.
    async fn thread_row(
        &self,
        mailbox_id: &str,
        thread_id: &str,
    ) -> Result<Option<ThreadSummary>, String> {
        self.cache()?
            .load_thread_row(
                self.account_id.clone(),
                mailbox_id.to_string(),
                thread_id.to_string(),
            )
            .await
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
    ) -> Result<(), String> {
        let op = flag_op(&flag, value)?;
        let Some(row) = self.thread_row(&mailbox_id, &thread_id).await? else {
            return email::set_flags_batch(&self.client, &[(latest_email_id, op)])
                .await
                .map_err(|e| e.to_string());
        };
        threads::set_thread_flag(&self.client, self.cache()?, &row, op)
            .await
            .map_err(|e| e.to_string())
    }

    /// Move a thread row's emails in `mailbox_id` to `dest_mailbox_id`.
    pub async fn move_thread(
        &self,
        mailbox_id: String,
        thread_id: String,
        latest_email_id: String,
        dest_mailbox_id: String,
    ) -> Result<(), String> {
        let Some(row) = self.thread_row(&mailbox_id, &thread_id).await? else {
            return email::move_batch(
                &self.client,
                &[latest_email_id],
                &mailbox_id,
                &dest_mailbox_id,
            )
            .await
            .map_err(|e| e.to_string());
        };
        threads::move_thread(&self.client, self.cache()?, &row, &dest_mailbox_id)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn fetch_body(&self, email_id: String) -> Result<FfiBodyResult, String> {
        let (body_markdown, body_plain, attachments) = email::get_body(&self.client, &email_id)
            .await
            .map_err(|e| e.to_string())?;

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

    pub async fn load_cached_folders(&self) -> Result<FfiFolderList, String> {
        let folders = self.cache()?.load_folders(self.account_id.clone()).await?;
        Ok(FfiFolderList::new(folders))
    }

    pub async fn search(&self, query: String) -> Result<FfiMessageList, String> {
        let filter = email::SearchFilter {
            text: Some(query),
            ..Default::default()
        };
        let (mut results, _) = email::search(&self.client, &filter, 200)
            .await
            .map_err(|e| e.to_string())?;
        for m in &mut results {
            m.account_id = self.account_id.clone();
        }
        Ok(FfiMessageList::new(results))
    }

    pub fn sender_address(&self) -> String {
        self.email_address.clone()
    }

    pub fn sender_choices(&self) -> Vec<String> {
        self.sender_choices.clone()
    }

    /// The address to reply from given the original's recipients: the first
    /// one an identity allows, else empty (use the default sender).
    pub fn reply_sender(&self, recipients: String) -> String {
        submit::reply_sender(&self.identities, &recipients).unwrap_or_default()
    }

    pub async fn send_message(
        &self,
        headers: super::ffi::FfiMessageHeaders,
        body: String,
    ) -> Result<(), String> {
        self.send(headers, body, &[]).await
    }

    pub async fn send_message_with_attachments(
        &self,
        headers: super::ffi::FfiMessageHeaders,
        body: String,
        attachments: &FfiOutgoingAttachments,
    ) -> Result<(), String> {
        let uploaded = submit::upload_attachments(&self.client, &attachments.items)
            .await
            .map_err(|e| e.to_string())?;
        self.send(headers, body, &uploaded).await
    }

    async fn send(
        &self,
        headers: super::ffi::FfiMessageHeaders,
        body: String,
        attachments: &[submit::UploadedAttachment],
    ) -> Result<(), String> {
        let setup = self.prepare_send(&headers.from, &headers.to)?;
        let req = submit::SendRequest {
            identity_id: &setup.identity_id,
            from: &setup.from,
            to: &setup.to_addrs,
            cc: &[],
            subject: &headers.subject,
            text_body: &body,
            html_body: None,
            drafts_mailbox_id: setup.drafts,
            sent_mailbox_id: setup.sent,
            in_reply_to: headers.in_reply_to.as_deref(),
            references: headers.references.as_deref(),
            attachments,
        };
        submit::send(&self.client, &req)
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub async fn wait_for_changes(&self) -> Result<String, String> {
        let mut rx = self.push_rx.lock().await;
        match tokio::time::timeout(std::time::Duration::from_secs(300), rx.recv()).await {
            Ok(Some(types)) => Ok(types),
            Ok(None) => Err("Push listener stopped".into()),
            Err(_timeout) => Ok(String::new()),
        }
    }

    /// The folders to sync history for, Inbox and Sent first. Empty unless
    /// the account opts in (`history_sync`).
    pub async fn history_sync_folders(&self) -> Result<FfiFolderList, String> {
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
    ) -> Result<super::ffi::FfiBackfillStep, String> {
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
        .await
        .map_err(|e| e.to_string())?;
        Ok(match step {
            BackfillStep::Extended => FfiBackfillStep::Extended,
            BackfillStep::Done => FfiBackfillStep::Done,
        })
    }
}
