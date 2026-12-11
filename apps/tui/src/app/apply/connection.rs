//! Push and connection results: push state changes, a push stream that ended,
//! its retry, and a reconnect.

use std::sync::atomic::Ordering;

use crate::app::{App, BgResult};

impl App {
    pub(super) fn apply_push_state_changed(&mut self, account_idx: usize, watch_generation: u64) {
        // Stale watcher — ignore events from a superseded push stream.
        if let Some(acct) = self.accounts.get(account_idx)
            && watch_generation != acct.watch_generation
        {
            log::debug!(
                "Ignoring stale PushStateChanged for '{}' (gen {} != current {})",
                acct.config.label,
                watch_generation,
                acct.watch_generation,
            );
            return;
        }
        // Refresh the active account: folders (counts), then its threads.
        // History sync pauses until its thread list is synced. Only the
        // active account refreshes, so only it pauses.
        let is_active = account_idx == self.active_account;
        if is_active {
            self.accounts[account_idx]
                .backfill_pause
                .store(true, Ordering::Relaxed);
            self.status = "State changed — refreshing…".into();
            self.spawn_load_folders();
        }
    }

    pub(super) fn apply_push_ended(
        &mut self,
        account_idx: usize,
        watch_generation: u64,
        error: Option<String>,
    ) {
        let Some(acct) = self.accounts.get_mut(account_idx) else {
            return;
        };
        // Stale watcher — a newer watcher has been spawned since this one started.
        if watch_generation != acct.watch_generation {
            log::debug!(
                "Ignoring stale PushEnded for '{}' (gen {} != current {})",
                acct.config.label,
                watch_generation,
                acct.watch_generation,
            );
            return;
        }
        match &error {
            Some(e) => log::warn!("Push ended for '{}': {e}", acct.config.label),
            None => log::info!("Push stream ended for '{}'", acct.config.label),
        }
        acct.last_error = error.or_else(|| Some("Push stream ended".into()));
        // Don't null the API client — push failures don't mean the
        // API is dead. Just re-spawn the watcher after a delay.
        let account_idx_copy = account_idx;
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            let _ = tx.send(BgResult::PushRetry {
                account_idx: account_idx_copy,
            });
        });
    }

    pub(super) fn apply_push_retry(&mut self, account_idx: usize) {
        if self
            .accounts
            .get(account_idx)
            .and_then(|a| a.client.as_ref())
            .is_some()
        {
            log::info!("Re-spawning push watcher for account {}", account_idx);
            self.spawn_watcher_for(account_idx);
        }
    }

    pub(super) fn apply_reconnected(
        &mut self,
        account_idx: usize,
        result: Result<neverlight_mail_core::client::JmapClient, String>,
    ) {
        self.reconnect_tasks.remove(&account_idx);
        match result {
            Ok(client) => {
                let Some(acct) = self.accounts.get_mut(account_idx) else {
                    return;
                };
                // If already connected (a prior reconnect won the race), drop
                // this duplicate client silently.
                if acct.client.is_some() {
                    log::debug!(
                        "Ignoring duplicate reconnect for '{}' (already connected)",
                        acct.config.label,
                    );
                    return;
                }
                log::info!(
                    "Reconnected '{}' after {} attempt(s)",
                    acct.config.label,
                    acct.reconnect_attempts,
                );
                acct.client = Some(client);
                acct.reconnect_attempts = 0;
                acct.last_error = None;
                self.spawn_watcher_for(account_idx);
                self.spawn_drain(account_idx);
                if account_idx == self.active_account {
                    self.spawn_load_folders();
                }
            }
            Err(e) => {
                let Some(acct) = self.accounts.get_mut(account_idx) else {
                    return;
                };
                acct.last_error = Some(e.clone());
                acct.reconnect_attempts = acct.reconnect_attempts.saturating_add(1);
                log::error!(
                    "Reconnect failed for '{}' (attempt {}): {}",
                    acct.config.label,
                    acct.reconnect_attempts,
                    e,
                );
                self.spawn_reconnect(account_idx);
            }
        }
    }
}
