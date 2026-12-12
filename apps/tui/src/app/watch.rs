use neverlight_mail_core::error::Failure;
use neverlight_mail_core::policy::{self, Doing, Response, Urgency};
use neverlight_mail_core::push::EventSourceConfig;
use neverlight_mail_core::session::JmapSession;

use super::{App, BgResult};

impl App {
    pub(super) fn spawn_watchers(&mut self) {
        for idx in 0..self.accounts.len() {
            self.spawn_watcher_for(idx);
        }
    }

    pub(super) fn spawn_watcher_for(&mut self, idx: usize) {
        let client = match &self.accounts[idx].client {
            Some(c) => c.clone(),
            None => return,
        };
        self.accounts[idx].watch_generation = self.accounts[idx].watch_generation.saturating_add(1);
        let generation = self.accounts[idx].watch_generation;
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let result = neverlight_mail_core::push::listen(
                &client,
                &EventSourceConfig::default(),
                |_state_change| {
                    let _ = tx.send(BgResult::PushStateChanged {
                        account_idx: idx,
                        watch_generation: generation,
                    });
                },
            )
            .await;

            let error = result.err();
            let _ = tx.send(BgResult::PushEnded {
                account_idx: idx,
                watch_generation: generation,
                error,
            });
        });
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
                self.status = format!(
                    "{}: sign-in rejected ({failure}). Restart to sign in again.",
                    self.accounts[account_idx].config.label
                );
            }
            Response::Resync => {
                if account_idx == self.active_account {
                    self.request_refresh(Urgency::Forced);
                }
            }
            // Shown by the caller; the session stays.
            Response::RetryLater | Response::Report => {}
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
