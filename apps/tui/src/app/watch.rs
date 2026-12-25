use neverlight_mail_core::config::ConfigNeedsInput;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::policy::{self, Doing, Response, Urgency};
use neverlight_mail_core::policy::{POLL_INTERVAL, PUSH_REPROBE_AFTER};
use neverlight_mail_core::push::{self, EventSourceConfig};
use neverlight_mail_core::session::JmapSession;
use neverlight_mail_core::setup::needs_input_after_connect_error;

use super::{App, BgResult};

impl App {
    pub(super) fn spawn_watchers(&mut self) {
        for idx in 0..self.accounts.len() {
            self.spawn_watcher_for(idx);
        }
    }

    /// Watch the account's push stream. `push::watch` listens again by
    /// itself; it returns only to reconnect or to poll (core policy, #17).
    pub(super) fn spawn_watcher_for(&mut self, idx: usize) {
        let acct = &mut self.accounts[idx];
        let Some(client) = acct.client.clone() else {
            return;
        };
        if let Some(poll) = acct.poll_task.take() {
            poll.abort();
        }
        acct.watch_generation = acct.watch_generation.saturating_add(1);
        let generation = acct.watch_generation;
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let stop = push::watch(&client, &EventSourceConfig::default(), |_state_change| {
                let _ = tx.send(BgResult::PushStateChanged {
                    account_idx: idx,
                    watch_generation: generation,
                });
            })
            .await;
            let _ = tx.send(BgResult::PushStopped {
                account_idx: idx,
                watch_generation: generation,
                stop,
            });
        });
    }

    /// No push: refresh every `POLL_INTERVAL`, and watch again after
    /// `PUSH_REPROBE_AFTER`.
    pub(super) fn spawn_poll(&mut self, idx: usize) {
        let acct = &mut self.accounts[idx];
        if let Some(poll) = acct.poll_task.take() {
            poll.abort();
        }
        let generation = acct.watch_generation;
        let tx = self.bg_tx.clone();
        acct.poll_task = Some(tokio::spawn(async move {
            let mut polled = std::time::Duration::ZERO;
            while polled < PUSH_REPROBE_AFTER {
                tokio::time::sleep(POLL_INTERVAL).await;
                polled += POLL_INTERVAL;
                let _ = tx.send(BgResult::PollTick {
                    account_idx: idx,
                    watch_generation: generation,
                });
            }
            let _ = tx.send(BgResult::PushRetry { account_idx: idx });
        }));
    }

    /// Do what a failure calls for (core policy, #17). The caller has
    /// already shown it and rolled back what it changed.
    pub(super) fn handle_failure(&mut self, account_idx: usize, failure: &Failure, doing: Doing) {
        let Some(acct) = self.accounts.get_mut(account_idx) else {
            return;
        };
        acct.last_error = Some(failure.message.clone());
        match policy::respond(failure.recovery, doing) {
            Response::Reconnect => {
                log::warn!(
                    "Reconnecting '{}' after a {doing:?} failure: {failure}",
                    acct.config.label
                );
                acct.client = None;
                acct.reconnect_attempts = acct.reconnect_attempts.saturating_add(1);
                self.spawn_reconnect(account_idx);
            }
            Response::PromptCredentials => {
                // Setup runs before the TUI starts, so the prompt is a
                // restart; retrying a rejected credential would only repeat.
                log::error!("Sign-in rejected for '{}': {failure}", acct.config.label);
                acct.client = None;
                if let Some(handle) = self.reconnect_tasks.remove(&account_idx) {
                    handle.abort();
                }
                let config = &self.accounts[account_idx].config;
                let label = &config.label;
                self.status = match needs_input_after_connect_error(config, failure) {
                    Some(ConfigNeedsInput::ConfirmMailbox(_)) => {
                        format!("{label}: restart to confirm whose mailbox this is.")
                    }
                    _ => {
                        format!("{label}: sign-in rejected ({failure}). Restart to sign in again.")
                    }
                };
            }
            Response::Resync => {
                if account_idx == self.active_account {
                    self.request_refresh(Urgency::Forced);
                }
            }
            // Shown by the caller; the session stays, and the sync is tried
            // again after a wait, unless a refresh gets there first (#146).
            Response::RetryLater => {
                let retry = acct.sync_retry.failed();
                log::info!(
                    "Retrying the sync of '{}' in {}s: {failure}",
                    acct.config.label,
                    retry.after.as_secs()
                );
                let tx = self.bg_tx.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(retry.after).await;
                    let _ = tx.send(BgResult::SyncRetry {
                        account_idx,
                        ticket: retry.ticket,
                    });
                });
            }
            // Shown by the caller; retrying won't help.
            Response::Report => {}
        }
    }

    pub(super) fn spawn_reconnect(&mut self, account_idx: usize) {
        if let Some(handle) = self.reconnect_tasks.remove(&account_idx) {
            handle.abort();
        }
        let acct = &self.accounts[account_idx];
        let config = acct.config.clone();
        let delay = policy::reconnect_delay(acct.reconnect_attempts);
        let tx = self.bg_tx.clone();
        log::info!(
            "Scheduling reconnect for '{}' in {}s (attempt {})",
            config.label,
            delay.as_secs(),
            acct.reconnect_attempts,
        );
        let handle = tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            let result = JmapSession::connect(&config)
                .await
                .map(|(_session, client)| client)
                .map_err(Failure::from);
            let _ = tx.send(BgResult::Reconnected {
                account_idx,
                result,
            });
        });
        self.reconnect_tasks.insert(account_idx, handle);
    }
}
