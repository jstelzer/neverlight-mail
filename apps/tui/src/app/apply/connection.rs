//! Push and connection results: push state changes, a push stream that ended,
//! its retry, and a reconnect.

use neverlight_mail_core::error::{Failure, Recovery};
use neverlight_mail_core::policy::{Doing, RetryTicket, Urgency};
use neverlight_mail_core::push::PushStop;

use crate::app::App;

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
        if account_idx == self.active_account {
            self.status = "State changed — refreshing…".into();
            self.request_refresh(Urgency::Forced);
        } else {
            self.check_for_new_mail(account_idx);
            self.sort_new_mail(account_idx);
        }
    }

    pub(super) fn apply_push_stopped(
        &mut self,
        account_idx: usize,
        watch_generation: u64,
        stop: PushStop,
    ) {
        let Some(acct) = self.accounts.get_mut(account_idx) else {
            return;
        };
        // Stale watcher — a newer watcher has been spawned since this one started.
        if watch_generation != acct.watch_generation {
            log::debug!(
                "Ignoring stale PushStopped for '{}' (gen {} != current {})",
                acct.config.label,
                watch_generation,
                acct.watch_generation,
            );
            return;
        }
        let message = stop.error().to_string();
        acct.last_error = Some(message.clone());
        match stop {
            PushStop::Reconnect(_) => {
                log::warn!("Push refused for '{}': {message}", acct.config.label);
                let failure = Failure {
                    recovery: Recovery::Reconnect,
                    message,
                };
                self.handle_failure(account_idx, &failure, Doing::Sync);
            }
            PushStop::Poll(_) => {
                log::info!("No push for '{}' ({message}); polling", acct.config.label);
                self.spawn_poll(account_idx);
            }
        }
    }

    pub(super) fn apply_poll_tick(&mut self, account_idx: usize, watch_generation: u64) {
        let current = self
            .accounts
            .get(account_idx)
            .is_some_and(|a| a.watch_generation == watch_generation);
        if current && account_idx == self.active_account {
            self.request_refresh(Urgency::Routine);
        } else if current {
            self.check_for_new_mail(account_idx);
            self.sort_new_mail(account_idx);
        }
    }

    /// A failed sync's wait is over: refresh, unless something synced since.
    pub(super) fn apply_sync_retry(&mut self, account_idx: usize, ticket: RetryTicket) {
        let due = self
            .accounts
            .get(account_idx)
            .is_some_and(|a| a.sync_retry.due(ticket));
        if due && account_idx == self.active_account {
            self.request_refresh(Urgency::Routine);
        } else if due {
            self.check_for_new_mail(account_idx);
            self.sort_new_mail(account_idx);
        }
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
        result: Result<neverlight_mail_core::client::JmapClient, Failure>,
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
                self.look_for_rules(account_idx);
                if account_idx == self.active_account {
                    self.spawn_load_folders();
                }
            }
            Err(e) => {
                let Some(acct) = self.accounts.get(account_idx) else {
                    return;
                };
                log::error!(
                    "Reconnect failed for '{}' (attempt {}): {e}",
                    acct.config.label,
                    acct.reconnect_attempts + 1,
                );
                self.handle_failure(account_idx, &e, Doing::Connect);
            }
        }
    }
}
