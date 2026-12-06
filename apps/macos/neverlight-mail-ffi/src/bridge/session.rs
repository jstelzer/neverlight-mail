use neverlight_mail_core::{backfill, email, mailbox, submit, sync, FlagOp};

use super::types::{
    to_ffi_backfill_result, FfiBackfillProgressList, FfiBodyResult, FfiFolderList, FfiJmapSession,
    FfiMessageList, FfiOutgoingAttachments,
};

struct SendSetup<'a> {
    identity_id: &'a str,
    drafts: &'a str,
    sent: &'a str,
    to_addrs: Vec<String>,
}

impl FfiJmapSession {
    fn prepare_send(&self, to: &str) -> Result<SendSetup<'_>, String> {
        let identity_id = self
            .identity_id
            .as_deref()
            .ok_or_else(|| "No sending identity available".to_string())?;
        let drafts = self.drafts_mailbox_id.as_deref().unwrap_or("");
        let sent = self.sent_mailbox_id.as_deref().unwrap_or("");
        let to_addrs = to.split(',').map(|s| s.trim().to_string()).collect();
        Ok(SendSetup {
            identity_id,
            drafts,
            sent,
            to_addrs,
        })
    }

    /// Remove a message from cache when the server says it no longer exists.
    /// Silently no-ops if cache is unavailable.
    async fn evict_gone_message(&self, email_id: &str) {
        if let Some(cache) = &self.cache {
            let _ = cache
                .remove_message(self.account_id.clone(), email_id.to_string())
                .await;
        }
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

    pub async fn fetch_messages(&self, mailbox_id: String) -> Result<FfiMessageList, String> {
        if let Some(cache) = &self.cache {
            let messages =
                sync::sync_emails(&self.client, cache, &self.account_id, &mailbox_id, 200)
                    .await
                    .map_err(|e| e.to_string())?;
            return Ok(FfiMessageList::new(messages));
        }

        // No cache — raw fetch with manual account_id stamp
        let (mut messages, _) = email::query_and_get(&self.client, &mailbox_id, 200, 0)
            .await
            .map_err(|e| e.to_string())?;
        for m in &mut messages {
            m.account_id = self.account_id.clone();
        }
        Ok(FfiMessageList::new(messages))
    }

    pub async fn load_cached_folders(&self) -> Result<FfiFolderList, String> {
        let cache = self
            .cache
            .as_ref()
            .ok_or_else(|| "Cache not available".to_string())?;
        let folders = cache.load_folders(self.account_id.clone()).await?;
        Ok(FfiFolderList::new(folders))
    }

    pub async fn load_thread(
        &self,
        thread_id: String,
        mailbox_ids_csv: String,
    ) -> Result<FfiMessageList, String> {
        let cache = self
            .cache
            .as_ref()
            .ok_or_else(|| "Cache not available".to_string())?;
        let mailbox_ids: Vec<String> = mailbox_ids_csv
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let messages = cache
            .load_thread(self.account_id.clone(), thread_id, mailbox_ids)
            .await?;
        Ok(FfiMessageList::new(messages))
    }

    pub async fn load_cached_messages(&self, mailbox_id: String) -> Result<FfiMessageList, String> {
        let cache = self
            .cache
            .as_ref()
            .ok_or_else(|| "Cache not available".to_string())?;
        let messages = cache
            .load_messages(self.account_id.clone(), mailbox_id, 200, 0)
            .await?;
        Ok(FfiMessageList::new(messages))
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

    pub async fn move_message(
        &self,
        email_id: String,
        source_mailbox_id: String,
        dest_mailbox_id: String,
    ) -> Result<(), String> {
        match email::move_to(
            &self.client,
            &email_id,
            &source_mailbox_id,
            &dest_mailbox_id,
        )
        .await
        {
            Err(neverlight_mail_core::client::JmapError::NotFound(_)) => {
                self.evict_gone_message(&email_id).await;
                Ok(())
            }
            other => other.map_err(|e| e.to_string()),
        }
    }

    pub fn sender_address(&self) -> String {
        self.email_address.clone()
    }

    pub async fn send_message(
        &self,
        to: String,
        subject: String,
        body: String,
        in_reply_to: Option<String>,
        references: Option<String>,
    ) -> Result<(), String> {
        let setup = self.prepare_send(&to)?;

        let req = submit::SendRequest {
            identity_id: setup.identity_id,
            from: &self.email_address,
            to: &setup.to_addrs,
            cc: &[],
            subject: &subject,
            text_body: &body,
            html_body: None,
            drafts_mailbox_id: setup.drafts,
            sent_mailbox_id: setup.sent,
            in_reply_to: in_reply_to.as_deref(),
            references: references.as_deref(),
            attachments: &[],
        };

        submit::send(&self.client, &req)
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub async fn send_message_with_attachments(
        &self,
        to: String,
        subject: String,
        body: String,
        in_reply_to: Option<String>,
        references: Option<String>,
        attachments: &FfiOutgoingAttachments,
    ) -> Result<(), String> {
        let setup = self.prepare_send(&to)?;

        let uploaded = submit::upload_attachments(&self.client, &attachments.items)
            .await
            .map_err(|e| e.to_string())?;

        let req = submit::SendRequest {
            identity_id: setup.identity_id,
            from: &self.email_address,
            to: &setup.to_addrs,
            cc: &[],
            subject: &subject,
            text_body: &body,
            html_body: None,
            drafts_mailbox_id: setup.drafts,
            sent_mailbox_id: setup.sent,
            in_reply_to: in_reply_to.as_deref(),
            references: references.as_deref(),
            attachments: &uploaded,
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

    pub async fn set_flag(
        &self,
        email_id: String,
        flag: String,
        value: bool,
    ) -> Result<(), String> {
        let op = match flag.as_str() {
            "seen" => FlagOp::SetSeen(value),
            "flagged" => FlagOp::SetFlagged(value),
            _ => return Err(format!("Unknown flag: {}", flag)),
        };
        match email::set_flag(&self.client, &email_id, &op).await {
            Err(neverlight_mail_core::client::JmapError::NotFound(_)) => {
                self.evict_gone_message(&email_id).await;
                Ok(())
            }
            other => other.map_err(|e| e.to_string()),
        }
    }

    pub async fn backfill_batch(
        &self,
        mailbox_id: String,
    ) -> Result<super::ffi::FfiBackfillBatchResult, String> {
        let cache = self
            .cache
            .as_ref()
            .ok_or_else(|| "Cache not available".to_string())?;
        let result = backfill::backfill_batch(
            &self.client,
            cache,
            &self.account_id,
            &mailbox_id,
            50,
            self.max_messages_per_mailbox,
        )
        .await
        .map_err(|e| e.to_string())?;
        Ok(to_ffi_backfill_result(&result))
    }

    pub async fn list_backfill_incomplete(&self) -> Result<FfiBackfillProgressList, String> {
        let cache = self
            .cache
            .as_ref()
            .ok_or_else(|| "Cache not available".to_string())?;
        let all = cache
            .list_backfill_progress(self.account_id.clone())
            .await?;
        let incomplete: Vec<_> = all.into_iter().filter(|p| !p.completed).collect();
        Ok(FfiBackfillProgressList::new(incomplete))
    }

    pub async fn reset_backfill(&self, mailbox_id: String) -> Result<(), String> {
        let cache = self
            .cache
            .as_ref()
            .ok_or_else(|| "Cache not available".to_string())?;
        cache
            .reset_backfill_progress(self.account_id.clone(), mailbox_id)
            .await
    }
}
