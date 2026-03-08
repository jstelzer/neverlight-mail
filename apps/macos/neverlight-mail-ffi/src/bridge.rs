use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::config::{self, ConfigNeedsInput};
use neverlight_mail_core::models::{AttachmentData, MessageSummary};
use neverlight_mail_core::session::JmapSession;
use neverlight_mail_core::setup::{SetupInput, SetupModel, SetupOutcome, SetupTransition};
use neverlight_mail_core::store::CacheHandle;
use neverlight_mail_core::{email, keyring, mailbox, push, submit, FlagOp};

#[swift_bridge::bridge]
mod ffi {
    #[swift_bridge(swift_repr = "struct")]
    struct FfiFolder {
        name: String,
        path: String,
        unread_count: u32,
        total_count: u32,
        mailbox_id: String,
        role: Option<String>,
        sort_order: u32,
    }

    #[swift_bridge(swift_repr = "struct")]
    struct FfiMessageSummary {
        email_id: String,
        account_id: String,
        subject: String,
        from: String,
        to: String,
        date: String,
        is_read: bool,
        is_starred: bool,
        has_attachments: bool,
        thread_id: Option<String>,
        mailbox_id: String,
        timestamp: i64,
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
        jmap_url: String,
        username: String,
        email: String,
    }

    extern "Rust" {
        type FfiJmapSession;

        fn ffi_resolve_accounts() -> Result<FfiAccountList, String>;
        fn ffi_store_token(username: String, jmap_url: String, token: String) -> Result<(), String>;
        fn ffi_setup_submit(
            jmap_url: String,
            username: String,
            token: String,
            email: String,
            label: String,
        ) -> Result<(), String>;
        async fn ffi_connect_account(account_id: String) -> Result<FfiJmapSession, String>;
        async fn ffi_load_cached_folders(account_id: String) -> Result<FfiFolderList, String>;

        async fn fetch_folders(&self) -> Result<FfiFolderList, String>;
        async fn fetch_messages(
            &self,
            mailbox_id: String,
        ) -> Result<FfiMessageList, String>;

        async fn fetch_body(
            &self,
            email_id: String,
        ) -> Result<FfiBodyResult, String>;

        async fn load_cached_folders(&self) -> Result<FfiFolderList, String>;
        async fn load_cached_messages(&self, mailbox_id: String) -> Result<FfiMessageList, String>;

        async fn search(
            &self,
            query: String,
        ) -> Result<FfiMessageList, String>;

        async fn move_message(
            &self,
            email_id: String,
            source_mailbox_id: String,
            dest_mailbox_id: String,
        ) -> Result<(), String>;

        async fn set_flag(
            &self,
            email_id: String,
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

pub struct FfiJmapSession {
    client: JmapClient,
    account_id: String,
    cache: Option<CacheHandle>,
    email_address: String,
    identity_id: Option<String>,
    drafts_mailbox_id: Option<String>,
    sent_mailbox_id: Option<String>,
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
        email_id: m.email_id.clone(),
        account_id: m.account_id.clone(),
        subject: m.subject.clone(),
        from: m.from.clone(),
        to: m.to.clone(),
        date: m.date.clone(),
        is_read: m.is_read,
        is_starred: m.is_starred,
        has_attachments: m.has_attachments,
        thread_id: m.thread_id.clone(),
        mailbox_id: m.mailbox_id.clone(),
        timestamp: m.timestamp,
        message_id: m.message_id.clone(),
        in_reply_to: m.in_reply_to.clone(),
        reply_to: m.reply_to.clone(),
        thread_depth: m.thread_depth,
    }
}

fn to_ffi_folder(f: &neverlight_mail_core::models::Folder) -> ffi::FfiFolder {
    ffi::FfiFolder {
        name: f.name.clone(),
        path: f.path.clone(),
        unread_count: f.unread_count,
        total_count: f.total_count,
        mailbox_id: f.mailbox_id.clone(),
        role: f.role.clone(),
        sort_order: f.sort_order,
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
            mailbox_id: f.mailbox_id.clone(),
            role: f.role.clone(),
            sort_order: f.sort_order,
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
            email_id: m.email_id.clone(),
            account_id: m.account_id.clone(),
            subject: m.subject.clone(),
            from: m.from.clone(),
            to: m.to.clone(),
            date: m.date.clone(),
            is_read: m.is_read,
            is_starred: m.is_starred,
            has_attachments: m.has_attachments,
            thread_id: m.thread_id.clone(),
            mailbox_id: m.mailbox_id.clone(),
            timestamp: m.timestamp,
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
            jmap_url: a.jmap_url.clone(),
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

// ---------------------------------------------------------------------------
// Free functions
// ---------------------------------------------------------------------------

fn ffi_resolve_accounts() -> Result<FfiAccountList, String> {
    match config::resolve_all_accounts() {
        Ok(accounts) => Ok(FfiAccountList {
            items: accounts
                .into_iter()
                .map(|a| ffi::FfiAccountInfo {
                    id: a.id,
                    label: a.label,
                    jmap_url: a.jmap_url,
                    username: a.username,
                    email: a.email_addresses.first().cloned().unwrap_or_default(),
                })
                .collect(),
        }),
        Err(ConfigNeedsInput::FullSetup) => Err("SETUP_NEEDED".to_string()),
        Err(ConfigNeedsInput::TokenOnly {
            account_id,
            username,
            jmap_url,
            ..
        }) => Err(format!(
            "TOKEN_NEEDED:{}:{}:{}",
            account_id, username, jmap_url
        )),
    }
}

fn ffi_store_token(username: String, jmap_url: String, token: String) -> Result<(), String> {
    keyring::set_password(&username, &jmap_url, &token)
}

fn ffi_setup_submit(
    jmap_url: String,
    username: String,
    token: String,
    email: String,
    label: String,
) -> Result<(), String> {
    use neverlight_mail_core::setup::FieldId;

    let needs = ConfigNeedsInput::FullSetup;
    let mut model = SetupModel::from_config_needs(&needs);

    model.update(SetupInput::SetField(FieldId::JmapUrl, jmap_url));
    model.update(SetupInput::SetField(FieldId::Username, username));
    model.update(SetupInput::SetField(FieldId::Token, token));
    model.update(SetupInput::SetField(FieldId::Email, email));
    model.update(SetupInput::SetField(FieldId::Label, label));

    if let Some(err) = model.validate() {
        return Err(err);
    }

    match model.update(SetupInput::Submit) {
        SetupTransition::Finished(SetupOutcome::Configured) => Ok(()),
        SetupTransition::Finished(SetupOutcome::Cancelled) => Err("Setup cancelled".to_string()),
        SetupTransition::Continue => Err(model.error.unwrap_or_else(|| "Setup failed".to_string())),
    }
}

async fn ffi_connect_account(account_id: String) -> Result<FfiJmapSession, String> {
    let accounts = config::resolve_all_accounts().map_err(|e| match e {
        ConfigNeedsInput::FullSetup => "SETUP_NEEDED".to_string(),
        ConfigNeedsInput::TokenOnly {
            account_id,
            username,
            jmap_url,
            ..
        } => format!("TOKEN_NEEDED:{}:{}:{}", account_id, username, jmap_url),
    })?;

    let account = accounts
        .into_iter()
        .find(|a| a.id == account_id)
        .ok_or_else(|| format!("Account '{}' not found", account_id))?;

    let email_address = account.email_addresses.first().cloned().unwrap_or_default();
    let (_session, client) = JmapSession::connect(&account).await?;

    // Pre-fetch identity + special mailbox IDs for sending
    let identity_id = submit::get_identities(&client)
        .await
        .ok()
        .and_then(|ids| ids.into_iter().next().map(|i| i.id));

    let folders = mailbox::fetch_all(&client).await.unwrap_or_default();
    let drafts_mailbox_id = mailbox::find_by_role(&folders, "drafts");
    let sent_mailbox_id = mailbox::find_by_role(&folders, "sent");

    Ok(FfiJmapSession {
        client,
        account_id,
        cache: CacheHandle::open("neverlight-mail").ok(),
        email_address,
        identity_id,
        drafts_mailbox_id,
        sent_mailbox_id,
    })
}

async fn ffi_load_cached_folders(account_id: String) -> Result<FfiFolderList, String> {
    let cache =
        CacheHandle::open("neverlight-mail").map_err(|e| format!("Cache not available: {e}"))?;
    let folders = cache.load_folders(account_id).await?;
    Ok(FfiFolderList {
        items: folders.iter().map(to_ffi_folder).collect(),
    })
}

// ---------------------------------------------------------------------------
// FfiJmapSession methods
// ---------------------------------------------------------------------------

impl FfiJmapSession {
    async fn fetch_folders(&self) -> Result<FfiFolderList, String> {
        let folders = mailbox::fetch_all(&self.client)
            .await
            .map_err(|e| e.to_string())?;

        if let Some(cache) = &self.cache {
            let _ = cache
                .save_folders(self.account_id.clone(), folders.clone())
                .await;
        }

        Ok(FfiFolderList {
            items: folders.iter().map(to_ffi_folder).collect(),
        })
    }

    async fn fetch_body(&self, email_id: String) -> Result<FfiBodyResult, String> {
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

        Ok(FfiBodyResult {
            markdown: body_markdown,
            plain: body_plain,
            attachments,
        })
    }

    async fn fetch_messages(&self, mailbox_id: String) -> Result<FfiMessageList, String> {
        let (messages, _query_result) =
            email::query_and_get(&self.client, &mailbox_id, 200, 0)
                .await
                .map_err(|e| e.to_string())?;

        if let Some(cache) = &self.cache {
            let _ = cache
                .save_messages(self.account_id.clone(), mailbox_id, messages.clone())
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
            items: folders.iter().map(to_ffi_folder).collect(),
        })
    }

    async fn load_cached_messages(&self, mailbox_id: String) -> Result<FfiMessageList, String> {
        let cache = self
            .cache
            .as_ref()
            .ok_or_else(|| "Cache not available".to_string())?;
        let messages = cache
            .load_messages(self.account_id.clone(), mailbox_id, 200, 0)
            .await?;
        Ok(FfiMessageList {
            items: messages.iter().map(to_ffi_summary).collect(),
        })
    }

    async fn search(&self, query: String) -> Result<FfiMessageList, String> {
        let filter = email::SearchFilter {
            text: Some(query),
            ..Default::default()
        };
        let (results, _) = email::search(&self.client, &filter, 200)
            .await
            .map_err(|e| e.to_string())?;
        Ok(FfiMessageList {
            items: results.iter().map(to_ffi_summary).collect(),
        })
    }

    async fn move_message(
        &self,
        email_id: String,
        source_mailbox_id: String,
        dest_mailbox_id: String,
    ) -> Result<(), String> {
        email::move_to(&self.client, &email_id, &source_mailbox_id, &dest_mailbox_id)
            .await
            .map_err(|e| e.to_string())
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
        _references: Option<String>,
    ) -> Result<(), String> {
        let identity_id = self
            .identity_id
            .as_deref()
            .ok_or_else(|| "No sending identity available".to_string())?;
        let drafts = self
            .drafts_mailbox_id
            .as_deref()
            .unwrap_or("");
        let sent = self
            .sent_mailbox_id
            .as_deref()
            .unwrap_or("");

        let to_addrs = to
            .split(',')
            .map(|s| s.trim().to_string())
            .collect::<Vec<_>>();

        let req = submit::SendRequest {
            identity_id,
            from: &self.email_address,
            to: &to_addrs,
            cc: &[],
            subject: &subject,
            text_body: &body,
            html_body: None,
            drafts_mailbox_id: drafts,
            sent_mailbox_id: sent,
            in_reply_to: in_reply_to.as_deref(),
            references: _references.as_deref(),
            attachments: &[],
        };

        submit::send(&self.client, &req)
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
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
        let identity_id = self
            .identity_id
            .as_deref()
            .ok_or_else(|| "No sending identity available".to_string())?;
        let drafts = self
            .drafts_mailbox_id
            .as_deref()
            .unwrap_or("");
        let sent = self
            .sent_mailbox_id
            .as_deref()
            .unwrap_or("");

        let to_addrs = to
            .split(',')
            .map(|s| s.trim().to_string())
            .collect::<Vec<_>>();

        // Upload blobs first
        let mut uploaded: Vec<submit::AttachmentBlob> = Vec::new();
        for att in &attachments.items {
            let blob_id = self
                .client
                .upload_blob(&att.data, &att.mime_type)
                .await
                .map_err(|e| e.to_string())?;
            uploaded.push(submit::AttachmentBlob {
                blob_id,
                type_: att.mime_type.clone(),
                name: att.filename.clone(),
                size: att.data.len() as u64,
            });
        }

        let req = submit::SendRequest {
            identity_id,
            from: &self.email_address,
            to: &to_addrs,
            cc: &[],
            subject: &subject,
            text_body: &body,
            html_body: None,
            drafts_mailbox_id: drafts,
            sent_mailbox_id: sent,
            in_reply_to: in_reply_to.as_deref(),
            references: references.as_deref(),
            attachments: &uploaded,
        };

        submit::send(&self.client, &req)
            .await
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    async fn wait_for_changes(&self) -> Result<bool, String> {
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

    async fn set_flag(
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
