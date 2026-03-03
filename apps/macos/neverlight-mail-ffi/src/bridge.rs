use std::sync::Arc;

use futures::StreamExt;
use neverlight_mail_core::config::{Config, ConfigNeedsInput, SmtpConfig};
use neverlight_mail_core::imap::ImapSession;
use neverlight_mail_core::keyring;
use neverlight_mail_core::models::{AttachmentData, MessageSummary};
use neverlight_mail_core::setup::{SetupInput, SetupModel, SetupOutcome, SetupTransition};
use neverlight_mail_core::smtp::{send_email, OutgoingEmail};
use neverlight_mail_core::store::CacheHandle;
use neverlight_mail_core::{EnvelopeHash, Flag, FlagOp, MailboxHash};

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
    struct FfiAttachmentInfo {
        filename: String,
        mime_type: String,
        data_size: u64,
        is_image: bool,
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
        fn ffi_store_password(username: String, server: String, password: String) -> Result<(), String>;
        fn ffi_store_smtp_password(account_id: String, password: String) -> Result<(), String>;
        fn ffi_setup_submit(
            server: String,
            port: String,
            username: String,
            password: String,
            email: String,
            starttls: bool,
            label: String,
            smtp_server: String,
            smtp_port: String,
            smtp_username: String,
            smtp_password: String,
            smtp_starttls: bool,
        ) -> Result<(), String>;
        async fn ffi_connect_account(account_id: String) -> Result<FfiImapSession, String>;
        async fn ffi_load_cached_folders(account_id: String) -> Result<FfiFolderList, String>;

        async fn fetch_folders(&self) -> Result<FfiFolderList, String>;
        async fn fetch_messages(
            &self,
            mailbox_hash: u64,
        ) -> Result<FfiMessageList, String>;

        async fn fetch_body(
            &self,
            envelope_hash: u64,
        ) -> Result<FfiBodyResult, String>;

        async fn load_cached_folders(&self) -> Result<FfiFolderList, String>;
        async fn load_cached_messages(&self, mailbox_hash: u64) -> Result<FfiMessageList, String>;

        async fn search(
            &self,
            query: String,
        ) -> Result<FfiMessageList, String>;

        async fn move_message(
            &self,
            envelope_hash: u64,
            source_mailbox_hash: u64,
            dest_mailbox_hash: u64,
        ) -> Result<(), String>;

        async fn set_flag(
            &self,
            envelope_hash: u64,
            mailbox_hash: u64,
            flag: String,
            value: bool,
        ) -> Result<(), String>;

        async fn send_message(
            &self,
            to: String,
            subject: String,
            body: String,
            in_reply_to: Option<String>,
            references: Option<String>,
        ) -> Result<(), String>;

        async fn send_message_with_attachments(
            &self,
            to: String,
            subject: String,
            body: String,
            in_reply_to: Option<String>,
            references: Option<String>,
            attachments: &FfiOutgoingAttachments,
        ) -> Result<(), String>;

        fn sender_address(&self) -> String;
        async fn wait_for_changes(&self) -> Result<bool, String>;
    }

    extern "Rust" {
        type FfiOutgoingAttachments;

        fn ffi_new_attachments() -> FfiOutgoingAttachments;
        fn add(&mut self, filename: String, mime_type: String, data: Vec<u8>);
        fn count(&self) -> usize;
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

    extern "Rust" {
        type FfiBodyResult;

        fn body_markdown(&self) -> &str;
        fn body_plain(&self) -> &str;
        fn attachment_count(&self) -> usize;
        fn attachment_info_at(&self, index: usize) -> Option<FfiAttachmentInfo>;
        fn attachment_bytes_at(&self, index: usize) -> Vec<u8>;
    }
}

pub struct FfiImapSession {
    inner: Arc<ImapSession>,
    account_id: String,
    cache: Option<CacheHandle>,
    smtp_config: Option<SmtpConfig>,
    email_address: String,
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

pub struct FfiBodyResult {
    markdown: String,
    plain: String,
    attachments: Vec<AttachmentData>,
}

pub struct FfiOutgoingAttachments {
    items: Vec<AttachmentData>,
}

fn ffi_new_attachments() -> FfiOutgoingAttachments {
    FfiOutgoingAttachments { items: vec![] }
}

impl FfiOutgoingAttachments {
    fn add(&mut self, filename: String, mime_type: String, data: Vec<u8>) {
        self.items.push(AttachmentData {
            filename,
            mime_type,
            data,
        });
    }

    fn count(&self) -> usize {
        self.items.len()
    }
}

fn to_ffi_summary(m: &MessageSummary) -> ffi::FfiMessageSummary {
    ffi::FfiMessageSummary {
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
    }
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

// FfiBodyResult accessors
impl FfiBodyResult {
    fn body_markdown(&self) -> &str {
        &self.markdown
    }

    fn body_plain(&self) -> &str {
        &self.plain
    }

    fn attachment_count(&self) -> usize {
        self.attachments.len()
    }

    fn attachment_info_at(&self, index: usize) -> Option<ffi::FfiAttachmentInfo> {
        self.attachments.get(index).map(|a| ffi::FfiAttachmentInfo {
            filename: a.filename.clone(),
            mime_type: a.mime_type.clone(),
            data_size: a.data.len() as u64,
            is_image: a.is_image(),
        })
    }

    fn attachment_bytes_at(&self, index: usize) -> Vec<u8> {
        self.attachments
            .get(index)
            .map(|a| a.data.clone())
            .unwrap_or_default()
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
    Ok(FfiImapSession {
        inner: session,
        account_id: String::new(),
        cache: CacheHandle::open("neverlight-mail").ok(),
        smtp_config: None,
        email_address: String::new(),
    })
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
            Err("SETUP_NEEDED".to_string())
        }
        Err(ConfigNeedsInput::PasswordOnly {
            account_id,
            server,
            username,
            ..
        }) => Err(format!(
            "PASSWORD_NEEDED:{}:{}:{}",
            account_id, username, server
        )),
    }
}

fn ffi_store_password(username: String, server: String, password: String) -> Result<(), String> {
    keyring::set_password(&username, &server, &password)
}

fn ffi_store_smtp_password(account_id: String, password: String) -> Result<(), String> {
    keyring::set_smtp_password(&account_id, &password)
}

fn ffi_setup_submit(
    server: String,
    port: String,
    username: String,
    password: String,
    email: String,
    starttls: bool,
    label: String,
    smtp_server: String,
    smtp_port: String,
    smtp_username: String,
    smtp_password: String,
    smtp_starttls: bool,
) -> Result<(), String> {
    use neverlight_mail_core::setup::FieldId;

    let needs = ConfigNeedsInput::FullSetup;
    let mut model = SetupModel::from_config_needs(&needs);

    // Set all fields
    model.update(SetupInput::SetField(FieldId::Server, server));
    model.update(SetupInput::SetField(FieldId::Port, port));
    model.update(SetupInput::SetField(FieldId::Username, username));
    model.update(SetupInput::SetField(FieldId::Password, password));
    model.update(SetupInput::SetField(FieldId::Email, email));
    model.update(SetupInput::SetToggle(FieldId::Starttls, starttls));
    model.update(SetupInput::SetField(FieldId::Label, label));
    model.update(SetupInput::SetField(FieldId::SmtpServer, smtp_server));
    model.update(SetupInput::SetField(FieldId::SmtpPort, smtp_port));
    model.update(SetupInput::SetField(FieldId::SmtpUsername, smtp_username));
    model.update(SetupInput::SetField(FieldId::SmtpPassword, smtp_password));
    model.update(SetupInput::SetToggle(FieldId::SmtpStarttls, smtp_starttls));

    // Validate
    if let Some(err) = model.validate() {
        return Err(err);
    }

    // Submit
    match model.update(SetupInput::Submit) {
        SetupTransition::Finished(SetupOutcome::Configured) => Ok(()),
        SetupTransition::Finished(SetupOutcome::Cancelled) => Err("Setup cancelled".to_string()),
        SetupTransition::Continue => Err(model.error.unwrap_or_else(|| "Setup failed".to_string())),
    }
}

async fn ffi_connect_account(account_id: String) -> Result<FfiImapSession, String> {
    let accounts = Config::resolve_all_accounts().map_err(|e| match e {
        ConfigNeedsInput::FullSetup => "SETUP_NEEDED".to_string(),
        ConfigNeedsInput::PasswordOnly {
            account_id,
            server,
            username,
            ..
        } => format!(
            "PASSWORD_NEEDED:{}:{}:{}",
            account_id, username, server
        ),
    })?;

    let account = accounts
        .into_iter()
        .find(|a| a.id == account_id)
        .ok_or_else(|| format!("Account '{}' not found", account_id))?;

    let smtp_config = account.smtp.clone();
    let email_address = account.email_addresses.first().cloned().unwrap_or_default();
    let imap_config = account.to_imap_config();
    let session = ImapSession::connect(imap_config).await?;
    Ok(FfiImapSession {
        inner: session,
        account_id,
        cache: CacheHandle::open("neverlight-mail").ok(),
        smtp_config: Some(smtp_config),
        email_address,
    })
}

async fn ffi_load_cached_folders(account_id: String) -> Result<FfiFolderList, String> {
    let cache = CacheHandle::open("neverlight-mail")
        .map_err(|e| format!("Cache not available: {e}"))?;
    let folders = cache.load_folders(account_id).await?;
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

impl FfiImapSession {
    async fn fetch_folders(&self) -> Result<FfiFolderList, String> {
        let folders = self.inner.fetch_folders().await?;

        if let Some(cache) = &self.cache {
            let core_folders: Vec<neverlight_mail_core::models::Folder> = folders
                .iter()
                .map(|f| neverlight_mail_core::models::Folder {
                    name: f.name.clone(),
                    path: f.path.clone(),
                    unread_count: f.unread_count,
                    total_count: f.total_count,
                    mailbox_hash: f.mailbox_hash,
                })
                .collect();
            let _ = cache
                .save_folders(self.account_id.clone(), core_folders)
                .await;
        }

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

    async fn fetch_body(
        &self,
        envelope_hash: u64,
    ) -> Result<FfiBodyResult, String> {
        let (body_markdown, body_plain, attachments) = self
            .inner
            .fetch_body(EnvelopeHash(envelope_hash))
            .await?;

        if let Some(cache) = &self.cache {
            let _ = cache
                .save_body(
                    self.account_id.clone(),
                    envelope_hash,
                    body_markdown.clone(),
                    body_plain.clone(),
                    attachments
                        .iter()
                        .map(|a| AttachmentData {
                            filename: a.filename.clone(),
                            mime_type: a.mime_type.clone(),
                            data: a.data.clone(),
                        })
                        .collect(),
                )
                .await;
        }

        Ok(FfiBodyResult {
            markdown: body_markdown,
            plain: body_plain,
            attachments,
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

        if let Some(cache) = &self.cache {
            let _ = cache
                .save_messages(self.account_id.clone(), mailbox_hash, messages.clone())
                .await;
        }

        Ok(FfiMessageList {
            items: messages.iter().map(to_ffi_summary).collect(),
        })
    }

    async fn load_cached_folders(&self) -> Result<FfiFolderList, String> {
        let cache = self
            .cache
            .as_ref()
            .ok_or_else(|| "Cache not available".to_string())?;
        let folders = cache.load_folders(self.account_id.clone()).await?;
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

    async fn load_cached_messages(&self, mailbox_hash: u64) -> Result<FfiMessageList, String> {
        let cache = self
            .cache
            .as_ref()
            .ok_or_else(|| "Cache not available".to_string())?;
        let messages = cache
            .load_messages(self.account_id.clone(), mailbox_hash, 200, 0)
            .await?;
        Ok(FfiMessageList {
            items: messages.iter().map(to_ffi_summary).collect(),
        })
    }

    async fn search(
        &self,
        query: String,
    ) -> Result<FfiMessageList, String> {
        let cache = self
            .cache
            .as_ref()
            .ok_or_else(|| "Cache not available".to_string())?;
        let results = cache.search(query).await?;
        Ok(FfiMessageList {
            items: results.iter().map(to_ffi_summary).collect(),
        })
    }

    async fn move_message(
        &self,
        envelope_hash: u64,
        source_mailbox_hash: u64,
        dest_mailbox_hash: u64,
    ) -> Result<(), String> {
        self.inner
            .move_messages(
                EnvelopeHash(envelope_hash),
                MailboxHash(source_mailbox_hash),
                MailboxHash(dest_mailbox_hash),
            )
            .await
    }

    fn sender_address(&self) -> String {
        self.email_address.clone()
    }

    async fn send_message(
        &self,
        to: String,
        subject: String,
        body: String,
        in_reply_to: Option<String>,
        references: Option<String>,
    ) -> Result<(), String> {
        let smtp_config = self
            .smtp_config
            .as_ref()
            .ok_or_else(|| "SMTP not configured for this account".to_string())?;

        let email = OutgoingEmail {
            from: self.email_address.clone(),
            to,
            subject,
            body,
            in_reply_to,
            references,
            attachments: Vec::new(),
        };

        send_email(smtp_config, &email).await
    }

    async fn send_message_with_attachments(
        &self,
        to: String,
        subject: String,
        body: String,
        in_reply_to: Option<String>,
        references: Option<String>,
        attachments: &FfiOutgoingAttachments,
    ) -> Result<(), String> {
        let smtp_config = self
            .smtp_config
            .as_ref()
            .ok_or_else(|| "SMTP not configured for this account".to_string())?;

        let email = OutgoingEmail {
            from: self.email_address.clone(),
            to,
            subject,
            body,
            in_reply_to,
            references,
            attachments: attachments.items.clone(),
        };

        send_email(smtp_config, &email).await
    }

    async fn wait_for_changes(&self) -> Result<bool, String> {
        let mut stream = self.inner.watch().await?;
        match tokio::time::timeout(
            std::time::Duration::from_secs(300),
            stream.next(),
        )
        .await
        {
            Ok(Some(Ok(_event))) => Ok(true),
            Ok(Some(Err(e))) => Err(format!("IDLE error: {e}")),
            Ok(None) => Ok(false), // stream ended
            Err(_timeout) => Ok(false),
        }
    }

    async fn set_flag(
        &self,
        envelope_hash: u64,
        mailbox_hash: u64,
        flag: String,
        value: bool,
    ) -> Result<(), String> {
        let flag_obj = match flag.as_str() {
            "seen" => Flag::SEEN,
            "flagged" => Flag::FLAGGED,
            "deleted" => Flag::TRASHED,
            "answered" => Flag::REPLIED,
            "draft" => Flag::DRAFT,
            _ => return Err(format!("Unknown flag: {}", flag)),
        };
        let op = if value {
            FlagOp::Set(flag_obj)
        } else {
            FlagOp::UnSet(flag_obj)
        };
        self.inner
            .set_flags(
                EnvelopeHash(envelope_hash),
                MailboxHash(mailbox_hash),
                vec![op],
            )
            .await
    }
}
