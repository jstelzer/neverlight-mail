//! Moves (trash, archive, a drag to a folder): queued one per account,
//! the row taken out at once, put back if the server refuses.

use cosmic::app::Task;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::models::ThreadSummary;
use neverlight_mail_core::policy::Doing;
use neverlight_mail_core::{rights, threads};

use super::super::{
    ActionKind, AppModel, MailboxIdentity, Message, MovedRow, PendingMoveIntent, Phase,
    RecoverableActionError, RetryAction, ShownList, ThreadIdentity,
};

impl AppModel {
    /// A move's answer: done, or refused and its row put back.
    pub(super) fn move_complete(
        &mut self,
        thread: ThreadIdentity,
        source: MailboxIdentity,
        epoch: u64,
        result: Result<(), Failure>,
    ) -> Task<Message> {
        if self.pending_move_epochs.get(&thread).copied() != Some(epoch) {
            log::debug!(
                "MoveOpComplete dropped (stale): thread_id={} epoch={} expected={:?}",
                thread.thread_id,
                epoch,
                self.pending_move_epochs.get(&thread),
            );
            self.stale_apply_drop_count = self.stale_apply_drop_count.saturating_add(1);
            return Task::none();
        }
        self.pending_move_epochs.remove(&thread);
        match result {
            Ok(()) => {
                log::debug!(
                    "MoveOpComplete OK: thread_id={} from={} epoch={}",
                    thread.thread_id,
                    source.mailbox_id,
                    epoch,
                );
                self.clear_error_surface();
                self.pending_move_restore.remove(&thread);
                // JMAP moves are atomic (Email/set with mailboxIds
                // patches); `move_thread` already updated the cache.
                self.mutation_in_flight_accounts.remove(&source.account_id);
                self.try_run_next_move_intent_for(&source.account_id)
            }
            Err(e) => {
                log::debug!(
                    "MoveOpComplete FAILED: thread_id={} from={} error={}",
                    thread.thread_id,
                    source.mailbox_id,
                    e,
                );
                if let Some(moved) = self.pending_move_restore.remove(&thread) {
                    self.restore_moved_thread(moved);
                }
                log::error!("Move operation failed: {}", e);
                self.set_recoverable_action_error(RecoverableActionError {
                    action: ActionKind::Move,
                    message: format!("Move failed: {}", e),
                    retry: RetryAction::Refresh,
                    email_id: None,
                    mailbox_id: Some(source.mailbox_id.clone()),
                });
                self.phase = Phase::Error;
                self.mutation_in_flight_accounts.remove(&source.account_id);

                let mut tasks: Vec<Task<Message>> = Vec::new();
                if let Some(idx) = self.account_index(&source.account_id) {
                    self.accounts[idx].new_mail.failed();
                    tasks.push(self.handle_failure(idx, &e, Doing::Action));
                }
                tasks.push(self.try_run_next_move_intent_for(&source.account_id));
                cosmic::task::batch(tasks)
            }
        }
    }

    /// The account's next change: the move queued, else a folder delete
    /// waiting for it (#331).
    pub(in crate::app) fn try_run_next_move_intent_for(
        &mut self,
        account_id: &str,
    ) -> Task<Message> {
        if let Some(next) = self.pending_move_intents.remove(account_id) {
            return self.dispatch(Message::RunMoveIntent(next));
        }
        self.run_waiting_folder_delete(account_id)
    }

    pub(super) fn queue_or_start_move(&mut self, intent: PendingMoveIntent) -> Task<Message> {
        let account_id = intent.source.account_id.clone();
        if self.mutation_in_flight_accounts.contains(&account_id) {
            log::debug!(
                "Move queued: thread_id={} (mutation in flight for {})",
                intent.thread.thread_id,
                account_id,
            );
            self.pending_move_intents.insert(account_id, intent);
            self.status_message = "Move queued...".into();
            return Task::none();
        }
        self.dispatch(Message::RunMoveIntent(intent))
    }

    pub(super) fn run_move_intent(&mut self, intent: PendingMoveIntent) -> Task<Message> {
        let source_account_id = intent.source.account_id.clone();
        if intent.source == intent.dest {
            return self.try_run_next_move_intent_for(&source_account_id);
        }
        let Some(client) = self.client_for_account(&intent.source.account_id) else {
            self.status_message = "Move failed: account is offline".into();
            return self.try_run_next_move_intent_for(&source_account_id);
        };
        let Some(cache) = self.cache.clone() else {
            return self.try_run_next_move_intent_for(&source_account_id);
        };
        let Some(index) = self.row_index(&intent.thread) else {
            log::debug!(
                "Move skipped (thread not in list): thread_id={} source_mailbox={}",
                intent.thread.thread_id,
                intent.source.mailbox_id,
            );
            return self.try_run_next_move_intent_for(&source_account_id);
        };
        let folders = self.folders_of(&source_account_id);
        if let Err(refused) =
            rights::check_move(folders, &intent.source.mailbox_id, &intent.dest.mailbox_id)
        {
            self.status_message = refused.to_string();
            return self.try_run_next_move_intent_for(&source_account_id);
        }
        let Some((removed, epoch)) = self.begin_move(&intent.thread, index) else {
            return self.try_run_next_move_intent_for(&source_account_id);
        };
        log::debug!(
            "Move dispatching: thread_id={} index={} from={} to={}",
            intent.thread.thread_id,
            index,
            intent.source.mailbox_id,
            intent.dest.mailbox_id,
        );
        let PendingMoveIntent {
            thread,
            source,
            dest,
        } = intent;
        // Not new mail when the next folder sync counts it there (#329).
        if let Some(idx) = self.account_index(&source.account_id) {
            let watch = &mut self.accounts[idx].new_mail;
            watch.removed(&source.mailbox_id, removed.unread_count);
            watch.added(&dest.mailbox_id, removed.unread_count);
        }
        cosmic::task::future(async move {
            let result = threads::move_thread(&client, &cache, &removed, &dest.mailbox_id)
                .await
                .map_err(Failure::from);
            Message::MoveOpComplete {
                thread,
                source,
                epoch,
                result,
            }
        })
    }

    /// A move of row `index` to the folder with `role` in its account.
    fn move_intent_for_index(&mut self, index: usize, role: &str) -> Option<PendingMoveIntent> {
        let thread = ThreadIdentity::of(self.threads.get(index)?);
        let acct = self
            .account_index(&thread.account_id)
            .and_then(|idx| self.accounts.get(idx))?;
        let Some(dest_id) = neverlight_mail_core::mailbox::find_by_role(&acct.folders, role) else {
            self.status_message = format!("{role} folder not found");
            return None;
        };
        Some(PendingMoveIntent {
            source: MailboxIdentity {
                account_id: thread.account_id.clone(),
                mailbox_id: thread.mailbox_id.clone(),
            },
            dest: MailboxIdentity {
                account_id: thread.account_id.clone(),
                mailbox_id: dest_id,
            },
            thread,
        })
    }

    pub(super) fn trash_intent_for_index(&mut self, index: usize) -> Option<PendingMoveIntent> {
        self.move_intent_for_index(index, "trash")
    }

    pub(super) fn archive_intent_for_index(&mut self, index: usize) -> Option<PendingMoveIntent> {
        self.move_intent_for_index(index, "archive")
    }

    /// Row `index` out of the list for a move of `thread`, kept to put back
    /// if the move fails, and the move's epoch.
    fn begin_move(
        &mut self,
        thread: &ThreadIdentity,
        index: usize,
    ) -> Option<(ThreadSummary, u64)> {
        let from = self.shown_list();
        let row = self.remove_thread_optimistic(index)?;
        let moved = MovedRow {
            from,
            index,
            row: row.clone(),
        };
        self.pending_move_restore.insert(thread.clone(), moved);
        self.mutation_in_flight_accounts
            .insert(thread.account_id.clone());
        self.mutation_epoch = self.mutation_epoch.saturating_add(1);
        self.pending_move_epochs
            .insert(thread.clone(), self.mutation_epoch);
        Some((row, self.mutation_epoch))
    }

    /// A failed move's row, back in the list it came from, selected. If
    /// that list isn't on screen any more, nothing: the one that is shows
    /// the thread where it is, which the failure left it. A reload while
    /// the move was out may have listed it already: then it's selected,
    /// not listed twice.
    fn restore_moved_thread(&mut self, moved: MovedRow) {
        let MovedRow { from, index, row } = moved;
        if from.is_none() || from != self.shown_list() {
            return;
        }
        let listed = |threads: &[ThreadSummary]| {
            threads
                .iter()
                .position(|t| t.account_id == row.account_id && t.thread_id == row.thread_id)
        };
        match (&from, &mut self.search.results) {
            // The results put it back in its place.
            (Some(ShownList::Search), Some(results)) => {
                results.unhide_thread(&row.account_id, &row.thread_id);
                self.show_search_rows();
            }
            (Some(ShownList::Search), None) => {}
            _ if listed(&self.threads).is_some() => {}
            _ => self
                .threads
                .insert(index.min(self.threads.len()), row.clone()),
        }
        if let Some(at) = listed(&self.threads) {
            self.selected_thread = Some(at);
        }
    }

    /// Optimistically remove a row from the list and adjust selection.
    pub(super) fn remove_thread_optimistic(&mut self, index: usize) -> Option<ThreadSummary> {
        if index >= self.threads.len() {
            return None;
        }
        let removed = self.threads.remove(index);
        // Out of the search's rows too, so a page doesn't bring it back
        // while the move is out (#236).
        if let Some(results) = &mut self.search.results {
            results.hide_thread(&removed.account_id, &removed.thread_id);
        }
        match self.selected_thread {
            Some(sel) if sel == index => {
                self.selected_thread = if self.threads.is_empty() {
                    None
                } else {
                    Some(index.min(self.threads.len() - 1))
                };
                self.clear_conversation();
            }
            Some(sel) if sel > index => {
                self.selected_thread = Some(sel - 1);
            }
            _ => {}
        }
        Some(removed)
    }
}

#[cfg(test)]
#[path = "moves_tests.rs"]
mod tests;
