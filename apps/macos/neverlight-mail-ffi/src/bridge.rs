use std::sync::Arc;

use neverlight_mail_core::imap::ImapSession;
use neverlight_mail_core::MailboxHash;

#[swift_bridge::bridge]
mod ffi {
    #[swift_bridge(swift_repr = "struct")]
    struct FfiFolder {
        name: String,
        path: String,
        unread_count: u32,
        total_count: u32,
        mailbox_hash: u64,
    }

    #[swift_bridge(swift_repr = "struct")]
    struct FfiMessageSummary {
        uid: u64,
        subject: String,
        from: String,
        to: String,
        date: String,
        is_read: bool,
        is_starred: bool,
        has_attachments: bool,
        thread_id: Option<u64>,
        envelope_hash: u64,
        timestamp: i64,
        mailbox_hash: u64,
        message_id: String,
        in_reply_to: Option<String>,
        reply_to: Option<String>,
        thread_depth: u32,
    }

    extern "Rust" {
        type FfiImapSession;

        async fn ffi_imap_connect(
            server: String,
            port: u16,
            username: String,
            password: String,
            use_starttls: bool,
        ) -> Result<FfiImapSession, String>;

        async fn fetch_folders(&self) -> Result<Vec<FfiFolder>, String>;

        async fn fetch_messages(
            &self,
            mailbox_hash: u64,
        ) -> Result<Vec<FfiMessageSummary>, String>;
    }
}

pub struct FfiImapSession {
    inner: Arc<ImapSession>,
}

async fn ffi_imap_connect(
    server: String,
    port: u16,
    username: String,
    password: String,
    use_starttls: bool,
) -> Result<FfiImapSession, String> {
    let config = neverlight_mail_core::config::Config {
        imap_server: server,
        imap_port: port,
        username,
        password,
        use_starttls,
        email_addresses: vec![],
    };

    let session = ImapSession::connect(config).await?;
    Ok(FfiImapSession { inner: session })
}

impl FfiImapSession {
    async fn fetch_folders(&self) -> Result<Vec<ffi::FfiFolder>, String> {
        let folders = self.inner.fetch_folders().await?;
        Ok(folders
            .into_iter()
            .map(|f| ffi::FfiFolder {
                name: f.name,
                path: f.path,
                unread_count: f.unread_count,
                total_count: f.total_count,
                mailbox_hash: f.mailbox_hash,
            })
            .collect())
    }

    async fn fetch_messages(
        &self,
        mailbox_hash: u64,
    ) -> Result<Vec<ffi::FfiMessageSummary>, String> {
        let messages = self
            .inner
            .fetch_messages(MailboxHash(mailbox_hash))
            .await?;
        Ok(messages
            .into_iter()
            .map(|m| ffi::FfiMessageSummary {
                uid: m.uid,
                subject: m.subject,
                from: m.from,
                to: m.to,
                date: m.date,
                is_read: m.is_read,
                is_starred: m.is_starred,
                has_attachments: m.has_attachments,
                thread_id: m.thread_id,
                envelope_hash: m.envelope_hash,
                timestamp: m.timestamp,
                mailbox_hash: m.mailbox_hash,
                message_id: m.message_id,
                in_reply_to: m.in_reply_to,
                reply_to: m.reply_to,
                thread_depth: m.thread_depth,
            })
            .collect())
    }
}
