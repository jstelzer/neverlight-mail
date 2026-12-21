//! The entry point: route each background result to its handler.

use crate::app::{App, BgResult};

impl App {
    /// Apply a background result to app state.
    pub fn apply(&mut self, result: BgResult) {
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
            BgResult::NewMailCheck {
                account_idx,
                result,
            } => self.apply_new_mail_check(account_idx, result),
            BgResult::MarkReadDue { thread_id, epoch } => {
                self.apply_mark_read_due(thread_id, epoch)
            }
            BgResult::FlagOp {
                account_id,
                thread_id,
                rollback,
                result,
            } => self.apply_flag_op(account_id, thread_id, rollback, result),
            BgResult::MoveOp {
                account_id,
                destination_name,
                thread,
                result,
            } => self.apply_move_op(account_id, destination_name, thread, result),
            BgResult::Search(result) => self.apply_search(result),
            BgResult::Draft(result) => self.apply_draft(result),
            BgResult::Outbox(result) => self.apply_outbox(result),
            BgResult::Attachment(result) => self.apply_attachment(result),
            BgResult::Vacation(result) => self.apply_vacation(result),
            BgResult::MaskedEmail(result) => self.apply_masked_email(result),
            BgResult::Contacts(result) => self.apply_contacts(result),
            BgResult::Folder(answer) => self.apply_folder(answer),
            BgResult::Rules(result) => self.apply_rules(result),
            BgResult::Original(update) => self.apply_original(update),
            BgResult::PushStateChanged {
                account_idx,
                watch_generation,
            } => self.apply_push_state_changed(account_idx, watch_generation),
            BgResult::PushStopped {
                account_idx,
                watch_generation,
                stop,
            } => self.apply_push_stopped(account_idx, watch_generation, stop),
            BgResult::PollTick {
                account_idx,
                watch_generation,
            } => self.apply_poll_tick(account_idx, watch_generation),
            BgResult::PushRetry { account_idx } => self.apply_push_retry(account_idx),
            BgResult::SyncRetry {
                account_idx,
                ticket,
            } => self.apply_sync_retry(account_idx, ticket),
            BgResult::Reconnected {
                account_idx,
                result,
            } => self.apply_reconnected(account_idx, result),
            BgResult::RefreshWatchdog { ticket } => self.apply_refresh_watchdog(ticket),
        }
        self.revalidate_selection();
    }
}
