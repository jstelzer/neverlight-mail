use neverlight_mail_core::FlagOp;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::{rights, threads};

use super::{App, BgResult, Lane};

impl App {
    /// Mark the selected thread read, or unread if it has nothing unread.
    pub(super) fn toggle_read(&mut self) {
        let Some(thread) = self.selected() else {
            return;
        };
        let op = FlagOp::SetSeen(thread.unread_count > 0);
        self.flag_selected_thread(op);
    }

    /// Star the selected thread's newest email, or unstar the whole thread.
    pub(super) fn toggle_star(&mut self) {
        let Some(thread) = self.selected() else {
            return;
        };
        let op = FlagOp::SetFlagged(!thread.is_starred);
        self.flag_selected_thread(op);
    }

    /// Apply `op` to the selected thread: optimistically in the list, then
    /// in the cache and on the server.
    fn flag_selected_thread(&mut self, op: FlagOp) {
        let Some((account_idx, thread)) = self.selected_with_account() else {
            return;
        };
        let Some(client) = self.accounts[account_idx].client.clone() else {
            return;
        };
        let folders = &self.accounts[account_idx].folders;
        if let Err(refused) = rights::check_flag(folders, &thread.latest.context_mailbox_id, op) {
            self.status = refused.to_string();
            return;
        }
        let changes = threads::thread_flag_changes(&thread, op);
        if changes.is_empty() {
            return;
        }
        let rollback: Vec<_> = thread
            .mailbox_emails
            .iter()
            .filter(|e| changes.iter().any(|c| c.email_id == e.email_id))
            .cloned()
            .collect();
        if let Some(row) = self.threads.get_mut(self.selected_thread) {
            row.apply_flag_changes(&changes);
        }

        let account_id = thread.account_id.clone();
        let lane_epoch = self.start_account_lane(&account_id, Lane::Flag);
        let cache = self.cache.clone();
        let tx = self.bg_tx.clone();
        let handle = tokio::spawn(async move {
            let result = threads::set_thread_flag(&client, &cache, &thread, op)
                .await
                .map_err(Failure::from);
            let _ = tx.send(BgResult::FlagOp {
                account_id: thread.account_id.clone(),
                lane_epoch,
                thread_id: thread.thread_id.clone(),
                rollback,
                result,
            });
        });
        self.register_account_lane_task(&account_id, Lane::Flag, handle);
    }

    /// Move the selected thread's emails in this mailbox to the folder with
    /// `target_role`.
    pub(super) fn move_to_folder(&mut self, target_role: &str) {
        let Some(dest_mailbox_id) =
            neverlight_mail_core::mailbox::find_by_role(&self.active().folders, target_role)
        else {
            self.status = format!("No {target_role} folder found");
            return;
        };
        let Some((account_idx, selected)) = self.selected_with_account() else {
            return;
        };
        let Some(client) = self.accounts[account_idx].client.clone() else {
            return;
        };
        let folders = &self.accounts[account_idx].folders;
        let from = &selected.latest.context_mailbox_id;
        if let Err(refused) = rights::check_move(folders, from, &dest_mailbox_id) {
            self.status = refused.to_string();
            return;
        }

        let idx = self.selected_thread;
        let thread = self.threads.remove(idx);
        if self.selected_thread >= self.threads.len() && !self.threads.is_empty() {
            self.selected_thread = self.threads.len() - 1;
        }
        if self.open_thread.as_deref() == Some(thread.thread_id.as_str()) {
            self.close_conversation();
        }

        let account_id = thread.account_id.clone();
        let lane_epoch = self.start_account_lane(&account_id, Lane::Mutation);
        let cache = self.cache.clone();
        let tx = self.bg_tx.clone();
        let destination_name = target_role.to_string();
        let handle = tokio::spawn(async move {
            let result = threads::move_thread(&client, &cache, &thread, &dest_mailbox_id)
                .await
                .map_err(Failure::from);
            let _ = tx.send(BgResult::MoveOp {
                account_id: thread.account_id.clone(),
                lane_epoch,
                destination_name,
                thread: Box::new(result.is_err().then_some((idx, thread))),
                result,
            });
        });
        self.register_account_lane_task(&account_id, Lane::Mutation, handle);
    }
}
