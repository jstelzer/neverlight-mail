//! Flag and move results: confirm the optimistic change or roll it back.

use neverlight_mail_core::error::{Failure, Recovery};

use neverlight_mail_core::models::{ThreadEmail, ThreadSummary};

use crate::app::{App, Lane, Phase};

impl App {
    pub(super) fn apply_flag_op(
        &mut self,
        account_id: String,
        lane_epoch: u64,
        thread_id: String,
        rollback: Vec<ThreadEmail>,
        result: Result<(), Failure>,
    ) {
        if lane_epoch != self.account_lane_epoch(&account_id, Lane::Flag) {
            return;
        }
        if let Err(e) = result {
            self.phase = Phase::Error;
            if let Some(thread) = self
                .threads
                .iter_mut()
                .find(|t| t.account_id == account_id && t.thread_id == thread_id)
            {
                thread.apply_flag_changes(&rollback);
            }
            self.status = format!("Flag error: {e}");
            if let Some(account_idx) = self.account_idx_by_id(&account_id) {
                if self.accounts[account_idx].client.is_none() || e.recovery == Recovery::Reconnect
                {
                    self.drop_client_and_reconnect(account_idx, "flag-failed");
                }
            }
        }
    }

    pub(super) fn apply_move_op(
        &mut self,
        account_id: String,
        lane_epoch: u64,
        destination_name: String,
        thread: Box<Option<(usize, ThreadSummary)>>,
        result: Result<(), Failure>,
    ) {
        if lane_epoch != self.account_lane_epoch(&account_id, Lane::Mutation) {
            return;
        }
        match result {
            Ok(()) => {
                self.phase = Phase::Idle;
                self.status = format!("Moved to {destination_name}.");
            }
            Err(e) => {
                self.phase = Phase::Error;
                // Re-insert the row on failure
                if let Some((idx, thread)) = *thread {
                    let insert_at = idx.min(self.threads.len());
                    self.threads.insert(insert_at, thread);
                }
                self.status = format!("Move error: {e}");
                if let Some(account_idx) = self.account_idx_by_id(&account_id) {
                    if self.accounts[account_idx].client.is_none()
                        || e.recovery == Recovery::Reconnect
                    {
                        self.drop_client_and_reconnect(account_idx, "move-failed");
                    }
                }
            }
        }
    }
}
