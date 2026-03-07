use std::collections::HashMap;
use std::sync::Arc;

use futures::StreamExt;
use indexmap::IndexMap;
use tokio::sync::Mutex;

use melib::backends::{
    BackendEventConsumer, EnvelopeHashBatch, FlagOp, IsSubscribedFn, MailBackend,
};
use melib::conf::AccountSettings;
use melib::imap::ImapType;
use melib::{AccountHash, EnvelopeHash, Mail, MailboxHash};

use crate::config::Config;
use crate::envelope::{envelope_to_summary, extract_body};
use crate::models::{AttachmentData, Folder, MessageSummary};

/// A live IMAP session backed by melib.
pub struct ImapSession {
    backend: Arc<Mutex<Box<ImapType>>>,
    /// Map from mailbox hash to folder path (for lookups).
    mailbox_paths: Mutex<HashMap<MailboxHash, String>>,
}

fn map_mailbox_counts(counts: (usize, usize)) -> (u32, u32) {
    let (unseen, total) = counts;
    (unseen as u32, total as u32)
}

impl std::fmt::Debug for ImapSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImapSession").finish_non_exhaustive()
    }
}

impl ImapSession {
    /// Connect to the IMAP server using the given config.
    pub async fn connect(config: Config) -> Result<Arc<Self>, String> {
        let mut extra = IndexMap::new();
        extra.insert("server_hostname".into(), config.imap_server.clone());
        extra.insert("server_username".into(), config.username.clone());
        extra.insert("server_password".into(), config.password.clone());
        extra.insert("server_port".into(), config.imap_port.to_string());
        extra.insert("use_tls".into(), "true".into());
        // Prefer conservative server behavior over throughput:
        // keep a single command connection to avoid provider connection limits.
        extra.insert("use_connection_pool".into(), "false".into());
        extra.insert(
            "use_starttls".into(),
            if config.use_starttls { "true" } else { "false" }.into(),
        );
        extra.insert("danger_accept_invalid_certs".into(), "false".into());

        let account_settings = AccountSettings {
            name: config.username.clone(),
            root_mailbox: "INBOX".into(),
            format: "imap".into(),
            identity: config.username.clone(),
            extra,
            ..Default::default()
        };

        let is_subscribed: IsSubscribedFn =
            (Arc::new(|_: &str| true) as Arc<dyn Fn(&str) -> bool + Send + Sync>).into();

        let event_consumer = BackendEventConsumer::new(Arc::new(
            |_account_hash: AccountHash, event: melib::backends::BackendEvent| {
                log::debug!("IMAP backend event: {:?}", event);
            },
        ));

        let backend = ImapType::new(&account_settings, is_subscribed, event_consumer)
            .map_err(|e| format!("Failed to create IMAP backend: {}", e))?;

        let session = ImapSession {
            backend: Arc::new(Mutex::new(backend)),
            mailbox_paths: Mutex::new(HashMap::new()),
        };

        // Verify we can connect
        {
            let backend = session.backend.lock().await;
            let online_future = backend
                .is_online()
                .map_err(|e| format!("IMAP is_online failed: {}", e))?;
            online_future
                .await
                .map_err(|e| format!("IMAP connection failed: {}", e))?;
        }

        Ok(Arc::new(session))
    }

    /// Fetch the list of folders (mailboxes) from the server.
    pub async fn fetch_folders(self: &Arc<Self>) -> Result<Vec<Folder>, String> {
        let future = {
            let backend = self.backend.lock().await;
            backend
                .mailboxes()
                .map_err(|e| format!("Failed to request mailboxes: {}", e))?
        };

        let mailboxes = future
            .await
            .map_err(|e| format!("Failed to fetch mailboxes: {}", e))?;

        let mut folders: Vec<Folder> = Vec::with_capacity(mailboxes.len());
        let mut path_map = HashMap::new();

        for (hash, mailbox) in &mailboxes {
            let counts = mailbox
                .count()
                .map_err(|e| format!("Failed to get mailbox count: {}", e))?;
            let (unseen, total) = map_mailbox_counts(counts);

            path_map.insert(*hash, mailbox.path().to_string());

            folders.push(Folder {
                name: mailbox.name().to_string(),
                path: mailbox.path().to_string(),
                unread_count: unseen,
                total_count: total,
                mailbox_hash: hash.0,
            });
        }

        // Sort: INBOX first, then alphabetical
        folders.sort_by(|a, b| {
            if a.path == "INBOX" {
                std::cmp::Ordering::Less
            } else if b.path == "INBOX" {
                std::cmp::Ordering::Greater
            } else {
                a.path.cmp(&b.path)
            }
        });

        *self.mailbox_paths.lock().await = path_map;

        Ok(folders)
    }

    /// Fetch message summaries (envelopes) for a mailbox.
    pub async fn fetch_messages(
        self: &Arc<Self>,
        mailbox_hash: MailboxHash,
    ) -> Result<Vec<MessageSummary>, String> {
        let stream = {
            let mut backend = self.backend.lock().await;
            backend
                .fetch(mailbox_hash)
                .map_err(|e| format!("Failed to start fetch: {}", e))?
        };

        let mut stream = std::pin::pin!(stream);
        let mut messages = Vec::new();

        while let Some(batch_result) = stream.next().await {
            let envelopes = batch_result.map_err(|e| format!("Error fetching envelopes: {}", e))?;

            for envelope in envelopes {
                messages.push(envelope_to_summary(&envelope, mailbox_hash));
            }
        }

        Ok(messages)
    }

    /// Set or unset flags on a single message.
    pub async fn set_flags(
        self: &Arc<Self>,
        envelope_hash: EnvelopeHash,
        mailbox_hash: MailboxHash,
        flags: Vec<FlagOp>,
    ) -> Result<(), String> {
        let future = {
            let mut backend = self.backend.lock().await;
            backend
                .set_flags(EnvelopeHashBatch::from(envelope_hash), mailbox_hash, flags)
                .map_err(|e| format!("Failed to request set_flags: {}", e))?
        };

        future
            .await
            .map_err(|e| format!("Failed to set flags: {}", e))?;
        Ok(())
    }

    /// Move a message from one mailbox to another.
    pub async fn move_messages(
        self: &Arc<Self>,
        envelope_hash: EnvelopeHash,
        source_mailbox_hash: MailboxHash,
        destination_mailbox_hash: MailboxHash,
    ) -> Result<(), String> {
        let future = {
            let mut backend = self.backend.lock().await;
            backend
                .copy_messages(
                    EnvelopeHashBatch::from(envelope_hash),
                    source_mailbox_hash,
                    destination_mailbox_hash,
                    true, // move = true
                )
                .map_err(|e| format!("Failed to request move: {}", e))?
        };

        future
            .await
            .map_err(|e| format!("Failed to move message: {}", e))?;
        Ok(())
    }

    /// Fetch and render the body of a single message, extracting attachments.
    /// Returns (markdown_body, plain_body, attachments).
    pub async fn fetch_body(
        self: &Arc<Self>,
        envelope_hash: EnvelopeHash,
    ) -> Result<(String, String, Vec<AttachmentData>), String> {
        let future = {
            let backend = self.backend.lock().await;
            backend
                .envelope_bytes_by_hash(envelope_hash)
                .map_err(|e| format!("Failed to request message bytes: {}", e))?
        };

        let bytes = future
            .await
            .map_err(|e| format!("Failed to fetch message bytes: {}", e))?;

        let mail = Mail::new(bytes, None).map_err(|e| format!("Failed to parse message: {}", e))?;

        let body_attachment = mail.body();
        let (text_plain, text_html, attachments) = extract_body(&body_attachment);

        let plain_rendered = crate::mime::render_body(text_plain.as_deref(), text_html.as_deref());
        let markdown_rendered =
            crate::mime::render_body_markdown(text_plain.as_deref(), text_html.as_deref());

        Ok((markdown_rendered, plain_rendered, attachments))
    }

    /// Start watching for backend events (IMAP IDLE or poll fallback).
    /// Returns a `'static` stream — safe to hold after releasing the lock.
    pub async fn watch(
        self: &Arc<Self>,
    ) -> Result<
        impl futures::Stream<Item = melib::error::Result<melib::backends::BackendEvent>>,
        String,
    > {
        let stream = {
            let backend = self.backend.lock().await;
            backend
                .watch()
                .map_err(|e| format!("Failed to start watch: {}", e))?
        };
        Ok(stream)
    }
}

#[cfg(test)]
mod tests {
    use super::map_mailbox_counts;

    #[test]
    fn mailbox_count_tuple_maps_to_unread_then_total() {
        let (unread, total) = map_mailbox_counts((3, 10));
        assert_eq!(unread, 3);
        assert_eq!(total, 10);
    }
}
