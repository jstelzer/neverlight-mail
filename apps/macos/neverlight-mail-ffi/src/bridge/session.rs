use neverlight_mail_core::{email, mailbox, push, submit, FlagOp};

use super::types::{FfiBodyResult, FfiFolderList, FfiJmapSession, FfiMessageList, FfiOutgoingAttachments};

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
        Ok(SendSetup { identity_id, drafts, sent, to_addrs })
    }

    pub async fn fetch_folders(&self) -> Result<FfiFolderList, String> {
        let folders = mailbox::fetch_all(&self.client)
            .await
            .map_err(|e| e.to_string())?;

        if let Some(cache) = &self.cache {
            let _ = cache
                .save_folders(self.account_id.clone(), folders.clone())
                .await;
        }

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
        let (messages, _query_result) =
            email::query_and_get(&self.client, &mailbox_id, 200, 0)
                .await
                .map_err(|e| e.to_string())?;

        if let Some(cache) = &self.cache {
            let _ = cache
                .save_messages(self.account_id.clone(), mailbox_id, messages.clone())
                .await;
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
        let (results, _) = email::search(&self.client, &filter, 200)
            .await
            .map_err(|e| e.to_string())?;
        Ok(FfiMessageList::new(results))
    }

    pub async fn move_message(
        &self,
        email_id: String,
        source_mailbox_id: String,
        dest_mailbox_id: String,
    ) -> Result<(), String> {
        email::move_to(&self.client, &email_id, &source_mailbox_id, &dest_mailbox_id)
            .await
            .map_err(|e| e.to_string())
    }

    pub fn sender_address(&self) -> String {
        self.email_address.clone()
    }

    // TODO: in_reply_to and references need SendRequest support in neverlight-mail-core
    pub async fn send_message(
        &self,
        to: String,
        subject: String,
        body: String,
        _in_reply_to: Option<String>,
        _references: Option<String>,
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
        };

        submit::send(&self.client, &req)
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    // TODO: attachments and in_reply_to/references need SendRequest support in neverlight-mail-core
    pub async fn send_message_with_attachments(
        &self,
        to: String,
        subject: String,
        body: String,
        _in_reply_to: Option<String>,
        _references: Option<String>,
        _attachments: &FfiOutgoingAttachments,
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
        };

        submit::send(&self.client, &req)
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub async fn wait_for_changes(&self) -> Result<bool, String> {
        let config = push::EventSourceConfig::default();
        let (tx, mut rx) = tokio::sync::oneshot::channel::<bool>();
        let mut tx = Some(tx);

        let result = tokio::time::timeout(
            std::time::Duration::from_secs(300),
            push::listen(&self.client, &config, |_change| {
                if let Some(sender) = tx.take() {
                    let _ = sender.send(true);
                }
            }),
        )
        .await;

        match rx.try_recv() {
            Ok(true) => Ok(true),
            _ => match result {
                Ok(Ok(())) => Ok(false),
                Ok(Err(e)) => Err(format!("Push error: {e}")),
                Err(_timeout) => Ok(false),
            },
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
        email::set_flag(&self.client, &email_id, &op)
            .await
            .map_err(|e| e.to_string())
    }
}
