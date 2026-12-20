//! Per-account state: config, client, folders, connection and reconnect
//! attempts (the backoff itself is core's policy, #17).

use super::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::config::AccountConfig;
use neverlight_mail_core::models::Folder;
use neverlight_mail_core::policy::{NewMailWatch, SyncRetry};

pub struct AccountState {
    pub config: AccountConfig,
    pub client: Option<JmapClient>,
    pub conn_state: ConnectionState,
    pub folders: Vec<Folder>,
    /// Maps mailbox path → JMAP mailbox ID.
    pub folder_map: HashMap<String, String>,
    pub collapsed: bool,
    /// Consecutive reconnect failures (reset on success).
    pub reconnect_attempts: u32,
    /// Last error message for diagnostics display.
    pub last_error: Option<String>,
    /// Retries of syncs that failed with `RetryLater` (core policy, #146).
    pub sync_retry: SyncRetry,
    /// New mail from one folder sync to the next (core policy, #329).
    pub new_mail: NewMailWatch,
    /// From addresses, the last sent from first (core `ordered_senders`,
    /// #152); empty until the first drain, when Send as stands in.
    pub senders: Vec<String>,
    /// History sync pause flag: set during head sync to avoid contention.
    pub backfill_pause: Arc<AtomicBool>,
    /// Push, or polling while the server has none (core policy, #17).
    pub push: PushMode,
    /// Its auto-reply, read after its folders sync (#178).
    pub auto_reply: crate::app::AutoReplyState,
    /// Its masked addresses (#177): the cache, then the server.
    pub masked: crate::app::MaskedEmails,
    /// Its masked list's reads and changes (#256): a read sent before a
    /// change doesn't replace the list.
    pub masked_reads: neverlight_mail_core::policy::ReadGuard,
    /// Whether its address books are syncing (#179): one sync at a time.
    pub contacts: crate::app::ContactsSyncing,
}

/// How an account learns of changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushMode {
    /// Its push stream is watched (`push::watch`).
    Listening,
    /// No push: refreshed every `POLL_INTERVAL`; push is tried again after
    /// `PUSH_REPROBE_AFTER` from `since`.
    Polling { since: std::time::Instant },
}

impl AccountState {
    pub fn new(config: AccountConfig) -> Self {
        AccountState {
            config,
            client: None,
            conn_state: ConnectionState::Disconnected,
            folders: Vec::new(),
            folder_map: HashMap::new(),
            collapsed: false,
            reconnect_attempts: 0,
            sync_retry: SyncRetry::new(),
            new_mail: NewMailWatch::default(),
            senders: Vec::new(),
            last_error: None,
            backfill_pause: Arc::new(AtomicBool::new(false)),
            push: PushMode::Listening,
            auto_reply: crate::app::AutoReplyState::default(),
            masked: crate::app::MaskedEmails::default(),
            masked_reads: Default::default(),
            contacts: crate::app::ContactsSyncing::Idle,
        }
    }

    pub fn rebuild_folder_map(&mut self) {
        self.folder_map.clear();
        for f in &self.folders {
            self.folder_map.insert(f.path.clone(), f.mailbox_id.clone());
        }
    }
}
