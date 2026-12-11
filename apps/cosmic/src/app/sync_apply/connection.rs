//! Account connections: connected, failed (with backoff and, for a rejected
//! credential, setup), and reconnecting.

use cosmic::app::Task;

use crate::app::{AppModel, ConnectionState, Message, Phase};

impl AppModel {
    pub(in crate::app) fn handle_account_connected_ok(
        &mut self,
        account_id: String,
        client: neverlight_mail_core::client::JmapClient,
    ) -> Task<Message> {
        log::info!("handle_account_connected_ok: account={}", account_id);
        let Some(idx) = self.account_index(&account_id) else {
            log::warn!(
                "handle_account_connected_ok: account {} not found in accounts list",
                account_id
            );
            return Task::none();
        };
        self.accounts[idx].client = Some(client.clone());
        self.accounts[idx].conn_state = ConnectionState::Syncing;
        if self.accounts[idx].reconnect_attempts > 0 {
            self.reconnect_count = self.reconnect_count.saturating_add(1);
        }
        self.accounts[idx].reconnect_attempts = 0;
        self.accounts[idx].last_error = None;
        self.clear_error_surface();

        let had_cached_folders = !self.accounts[idx].folders.is_empty();

        if !had_cached_folders {
            self.status_message = format!(
                "{}: Connected. Loading folders...",
                self.accounts[idx].config.label
            );
        } else {
            self.status_message = format!(
                "{}: {} folders (syncing...)",
                self.accounts[idx].config.label,
                self.accounts[idx].folders.len()
            );
        }
        self.phase = Phase::Loading;

        let cache = self.cache.clone();
        let aid = account_id.clone();

        self.refresh_epoch = self.refresh_epoch.saturating_add(1);
        let epoch = self.refresh_epoch;
        cosmic::task::future(async move {
            let result = if let Some(ref cache) = cache {
                neverlight_mail_core::sync::sync_mailboxes(&client, cache, &aid)
                    .await
                    .map_err(|e| e.to_string())
            } else {
                neverlight_mail_core::mailbox::fetch_all(&client)
                    .await
                    .map_err(|e| e.to_string())
            };
            Message::SyncFoldersComplete {
                account_id: aid,
                epoch,
                result,
            }
        })
    }

    pub(in crate::app) fn handle_account_connected_err(
        &mut self,
        account_id: String,
        e: neverlight_mail_core::error::Failure,
    ) -> Task<Message> {
        let Some(idx) = self.account_index(&account_id) else {
            return Task::none();
        };
        self.accounts[idx].conn_state = ConnectionState::Error(e.message.clone());
        self.accounts[idx].last_error = Some(e.message.clone());
        self.accounts[idx].reconnect_attempts =
            self.accounts[idx].reconnect_attempts.saturating_add(1);
        let (label, attempt) = (
            &self.accounts[idx].config.label,
            self.accounts[idx].reconnect_attempts,
        );
        log::error!("JMAP connection failed for '{label}' (attempt {attempt}): {e}");

        let has_folders = !self.accounts[idx].folders.is_empty();
        let label = &self.accounts[idx].config.label;

        // Only a rejected credential opens setup; offline etc. just retries.
        let needs = neverlight_mail_core::setup::needs_input_after_connect_error(
            &self.accounts[idx].config,
            &e,
        )
        .filter(|_| !has_folders && self.setup_model.is_none() && self.accounts.len() == 1);
        if let Some(needs) = needs {
            let mut model = neverlight_mail_core::setup::SetupModel::from_config_needs(&needs);
            model.error = Some(format!("Connection failed: {e}"));
            self.setup_model = Some(model);
        }

        if !has_folders {
            self.set_status_error(format!("{}: Connection failed: {}", label, e));
        } else {
            self.status_message = format!(
                "{}: {} folders (offline — {})",
                label,
                self.accounts[idx].folders.len(),
                e
            );
        }

        let delay = self.accounts[idx].reconnect_backoff();
        let aid = account_id.clone();
        log::info!(
            "Scheduling reconnect for '{}' in {}s",
            self.accounts[idx].config.label,
            delay.as_secs(),
        );
        cosmic::task::future(async move {
            tokio::time::sleep(delay).await;
            Message::ForceReconnect(aid)
        })
    }

    pub(in crate::app) fn handle_force_reconnect(&mut self, account_id: &str) -> Task<Message> {
        let Some(idx) = self.account_index(account_id) else {
            return Task::none();
        };
        let acct = &mut self.accounts[idx];
        if matches!(
            acct.conn_state,
            ConnectionState::Connecting | ConnectionState::Syncing
        ) {
            return Task::none();
        }
        if acct.client.is_some() && matches!(acct.conn_state, ConnectionState::Connected) {
            return Task::none();
        }
        acct.client = None;
        acct.conn_state = ConnectionState::Connecting;
        let config = acct.config.clone();
        let aid = account_id.to_string();
        self.status_message = format!("{}: Reconnecting...", acct.config.label);
        crate::app::connect_account(config, aid)
    }
}
