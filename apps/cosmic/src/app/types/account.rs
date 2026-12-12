//! Per-account state: config, client, folders, connection and reconnect
//! attempts (the backoff itself is core's policy, #17).

use super::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::config::AccountConfig;
use neverlight_mail_core::models::Folder;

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
    /// History sync pause flag: set during head sync to avoid contention.
    pub backfill_pause: Arc<AtomicBool>,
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
            last_error: None,
            backfill_pause: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn rebuild_folder_map(&mut self) {
        self.folder_map.clear();
        for f in &self.folders {
            self.folder_map.insert(f.path.clone(), f.mailbox_id.clone());
        }
    }
}
