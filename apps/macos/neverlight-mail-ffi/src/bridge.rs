use std::sync::Arc;

use neverlight_mail_core::config::{Config, ConfigNeedsInput};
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

    #[swift_bridge(swift_repr = "struct")]
    struct FfiAccountInfo {
        id: String,
        label: String,
        imap_server: String,
        username: String,
        email: String,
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

        fn ffi_resolve_accounts() -> Result<FfiAccountList, String>;
        async fn ffi_connect_account(account_id: String) -> Result<FfiImapSession, String>;

        async fn fetch_folders(&self) -> Result<FfiFolderList, String>;
        async fn fetch_messages(
            &self,
            mailbox_hash: u64,
        ) -> Result<FfiMessageList, String>;
    }

    extern "Rust" {
        type FfiFolderList;

        fn folder_count(&self) -> usize;
        fn folder_at(&self, index: usize) -> Option<FfiFolder>;
    }

    extern "Rust" {
        type FfiMessageList;

        fn message_count(&self) -> usize;
        fn message_at(&self, index: usize) -> Option<FfiMessageSummary>;
    }

    extern "Rust" {
        type FfiAccountList;

        fn account_count(&self) -> usize;
        fn account_at(&self, index: usize) -> Option<FfiAccountInfo>;
    }
}

pub struct FfiImapSession {
    inner: Arc<ImapSession>,
}

pub struct FfiFolderList {
    items: Vec<ffi::FfiFolder>,
}

pub struct FfiMessageList {
    items: Vec<ffi::FfiMessageSummary>,
}

pub struct FfiAccountList {
    items: Vec<ffi::FfiAccountInfo>,
}

// FfiFolderList accessors
impl FfiFolderList {
    fn folder_count(&self) -> usize {
        self.items.len()
    }

    fn folder_at(&self, index: usize) -> Option<ffi::FfiFolder> {
        self.items.get(index).map(|f| ffi::FfiFolder {
            name: f.name.clone(),
            path: f.path.clone(),
            unread_count: f.unread_count,
            total_count: f.total_count,
            mailbox_hash: f.mailbox_hash,
        })
    }
}

// FfiMessageList accessors
impl FfiMessageList {
    fn message_count(&self) -> usize {
        self.items.len()
    }

    fn message_at(&self, index: usize) -> Option<ffi::FfiMessageSummary> {
        self.items.get(index).map(|m| ffi::FfiMessageSummary {
            uid: m.uid,
            subject: m.subject.clone(),
            from: m.from.clone(),
            to: m.to.clone(),
            date: m.date.clone(),
            is_read: m.is_read,
            is_starred: m.is_starred,
            has_attachments: m.has_attachments,
            thread_id: m.thread_id,
            envelope_hash: m.envelope_hash,
            timestamp: m.timestamp,
            mailbox_hash: m.mailbox_hash,
            message_id: m.message_id.clone(),
            in_reply_to: m.in_reply_to.clone(),
            reply_to: m.reply_to.clone(),
            thread_depth: m.thread_depth,
        })
    }
}

// FfiAccountList accessors
impl FfiAccountList {
    fn account_count(&self) -> usize {
        self.items.len()
    }

    fn account_at(&self, index: usize) -> Option<ffi::FfiAccountInfo> {
        self.items.get(index).map(|a| ffi::FfiAccountInfo {
            id: a.id.clone(),
            label: a.label.clone(),
            imap_server: a.imap_server.clone(),
            username: a.username.clone(),
            email: a.email.clone(),
        })
    }
}

async fn ffi_imap_connect(
    server: String,
    port: u16,
    username: String,
    password: String,
    use_starttls: bool,
) -> Result<FfiImapSession, String> {
    let config = Config {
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

fn ffi_resolve_accounts() -> Result<FfiAccountList, String> {
    match Config::resolve_all_accounts() {
        Ok(accounts) => Ok(FfiAccountList {
            items: accounts
                .into_iter()
                .map(|a| ffi::FfiAccountInfo {
                    id: a.id,
                    label: a.label,
                    imap_server: a.imap_server,
                    username: a.username,
                    email: a.email_addresses.first().cloned().unwrap_or_default(),
                })
                .collect(),
        }),
        Err(ConfigNeedsInput::FullSetup) => {
            Err("No accounts configured — run setup first".to_string())
        }
        Err(ConfigNeedsInput::PasswordOnly {
            account_id,
            username,
            ..
        }) => Err(format!(
            "Password missing for account '{}' (user: {})",
            account_id, username
        )),
    }
}

async fn ffi_connect_account(account_id: String) -> Result<FfiImapSession, String> {
    let accounts = Config::resolve_all_accounts().map_err(|e| match e {
        ConfigNeedsInput::FullSetup => "No accounts configured — run setup first".to_string(),
        ConfigNeedsInput::PasswordOnly {
            account_id,
            username,
            ..
        } => format!(
            "Password missing for account '{}' (user: {})",
            account_id, username
        ),
    })?;

    let account = accounts
        .into_iter()
        .find(|a| a.id == account_id)
        .ok_or_else(|| format!("Account '{}' not found", account_id))?;

    let imap_config = account.to_imap_config();
    let session = ImapSession::connect(imap_config).await?;
    Ok(FfiImapSession { inner: session })
}

impl FfiImapSession {
    async fn fetch_folders(&self) -> Result<FfiFolderList, String> {
        let folders = self.inner.fetch_folders().await?;
        Ok(FfiFolderList {
            items: folders
                .into_iter()
                .map(|f| ffi::FfiFolder {
                    name: f.name,
                    path: f.path,
                    unread_count: f.unread_count,
                    total_count: f.total_count,
                    mailbox_hash: f.mailbox_hash,
                })
                .collect(),
        })
    }

    async fn fetch_messages(
        &self,
        mailbox_hash: u64,
    ) -> Result<FfiMessageList, String> {
        let messages = self
            .inner
            .fetch_messages(MailboxHash(mailbox_hash))
            .await?;
        Ok(FfiMessageList {
            items: messages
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
                .collect(),
        })
    }
}
