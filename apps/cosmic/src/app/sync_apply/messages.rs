//! Message sync results for the shown mailbox: apply the synced first page,
//! or drop the client and reconnect on failure.

use std::time::Instant;

use cosmic::app::Task;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::models::{PageEnd, ThreadSummary};
use neverlight_mail_core::policy::{Doing, Urgency};

use crate::app::{AppModel, ConnectionState, Message, Phase};

impl AppModel {
    pub(in crate::app) fn handle_sync_messages_ok(
        &mut self,
        account_id: String,
        mailbox_id: String,
        epoch: u64,
        (threads, end): (Vec<ThreadSummary>, PageEnd),
    ) -> Task<Message> {
        if epoch != self.message_epoch {
            self.stale_apply_drop_count = self.stale_apply_drop_count.saturating_add(1);
            return Task::none();
        }
        if self
            .active_account
            .and_then(|i| self.accounts.get(i))
            .map(|a| a.config.id.as_str())
            != Some(account_id.as_str())
            || self.selected_mailbox().as_deref() != Some(mailbox_id.as_str())
            || self.search_phase.is_active()
        {
            self.stale_apply_drop_count = self.stale_apply_drop_count.saturating_add(1);
            return Task::none();
        }
        if let Some(idx) = self.active_account
            && let Some(acct) = self.accounts.get_mut(idx)
        {
            acct.conn_state = ConnectionState::Connected;
            // Resume history sync now the head is synced
            acct.backfill_pause
                .store(false, std::sync::atomic::Ordering::Relaxed);
        }
        self.clear_error_surface();
        self.phase = Phase::Idle;
        self.message_abort = None;
        // The synced page supersedes any cached page still loading.
        if let Some(handle) = self.folder_abort.take() {
            handle.abort();
        }
        self.last_sync_at = Some(Instant::now());
        self.status_message = format!("{} conversations (synced)", threads.len());
        self.replace_threads(threads, end.into());

        // Dispatch the deferred pending refresh now that the message sync is done.
        if self.refresh_pending_after_sync {
            self.refresh_pending_after_sync = false;
            return self.dispatch(Message::Refresh(Urgency::Forced));
        }
        Task::none()
    }

    pub(in crate::app) fn handle_sync_messages_err(
        &mut self,
        account_id: &str,
        epoch: u64,
        e: &Failure,
    ) -> Task<Message> {
        if epoch != self.message_epoch {
            self.stale_apply_drop_count = self.stale_apply_drop_count.saturating_add(1);
            return Task::none();
        }
        self.message_abort = None;
        // A reconnect or resync starts a fresh sync.
        self.refresh_pending_after_sync = false;
        self.status_message = format!("Sync failed: {e}");
        self.set_status_error(self.status_message.clone());
        let Some(idx) = self.account_index(account_id) else {
            log::error!("Message sync failed: {e}");
            return Task::none();
        };
        log::error!(
            "Message sync failed for '{}': {e}",
            self.accounts[idx].config.label
        );
        self.handle_failure(idx, e, Doing::Sync)
    }
}
