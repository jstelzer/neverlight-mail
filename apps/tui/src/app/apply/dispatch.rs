//! The entry point: route each background result to its handler.

use crate::app::{App, BgResult, Phase};

impl App {
    /// Apply a background result to app state.
    pub fn apply(&mut self, result: BgResult) {
        self.check_refresh_watchdog();
        match result {
            BgResult::Folders {
                account_idx,
                lane_epoch,
                result,
            } => self.apply_folders(account_idx, lane_epoch, result),
            BgResult::Threads {
                account_idx,
                lane_epoch,
                folder_idx,
                mailbox_id,
                source,
                result,
            } => self.apply_threads(
                account_idx,
                lane_epoch,
                folder_idx,
                mailbox_id,
                source,
                result,
            ),
            BgResult::MoreThreads {
                account_idx,
                lane_epoch,
                mailbox_id,
                after,
                result,
            } => self.apply_more_threads(account_idx, lane_epoch, mailbox_id, after, result),
            BgResult::Conversation {
                account_id,
                lane_epoch,
                thread_id,
                result,
            } => self.apply_conversation(account_id, lane_epoch, thread_id, result),
            BgResult::FlagOp {
                account_id,
                lane_epoch,
                thread_id,
                rollback,
                result,
            } => self.apply_flag_op(account_id, lane_epoch, thread_id, rollback, result),
            BgResult::MoveOp {
                account_id,
                lane_epoch,
                destination_name,
                thread,
                result,
            } => self.apply_move_op(account_id, lane_epoch, destination_name, thread, result),
            BgResult::SearchResults { lane_epoch, result } => {
                self.apply_search_results(lane_epoch, result)
            }
            BgResult::Draft(result) => self.apply_draft(result),
            BgResult::Outbox(result) => self.apply_outbox(result),
            BgResult::Attachment(result) => self.apply_attachment(result),
            BgResult::PushStateChanged {
                account_idx,
                watch_generation,
            } => self.apply_push_state_changed(account_idx, watch_generation),
            BgResult::PushEnded {
                account_idx,
                watch_generation,
                error,
            } => self.apply_push_ended(account_idx, watch_generation, error),
            BgResult::PushRetry { account_idx } => self.apply_push_retry(account_idx),
            BgResult::Reconnected {
                account_idx,
                result,
            } => self.apply_reconnected(account_idx, result),
        }
        if self.phase != Phase::Refreshing {
            self.clear_refresh_watchdog();
        }
        self.revalidate_selection();
    }
}
