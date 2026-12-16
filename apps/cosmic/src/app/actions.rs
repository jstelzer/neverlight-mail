use cosmic::app::Task;
use neverlight_mail_core::FlagOp;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::models::ThreadSummary;
use neverlight_mail_core::policy::Doing;
use neverlight_mail_core::{rights, threads};

use super::{
    ActionKind, AppModel, FlagIntentKind, MailboxIdentity, Message, PendingFlagIntent,
    PendingMoveIntent, Phase, RecoverableActionError, RetryAction, ThreadIdentity,
};

impl AppModel {
    pub(super) fn handle_actions(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::AutoMarkRead(thread_id) => {
                if self.auto_read_suppressed {
                    return Task::none();
                }
                let still_selected = self
                    .selected_thread
                    .and_then(|i| self.threads.get(i))
                    .is_some_and(|t| t.thread_id == thread_id && t.unread_count > 0);
                if let (true, Some(index)) = (still_selected, self.selected_thread) {
                    return self.dispatch(Message::ToggleRead(index));
                }
            }
            Message::ToggleRead(index) => {
                if let Some(thread) = self.threads.get(index) {
                    return self.queue_or_start_flag(PendingFlagIntent {
                        thread: ThreadIdentity::of(thread),
                        kind: FlagIntentKind::ToggleRead,
                    });
                }
            }
            Message::ToggleStar(index) => {
                if let Some(thread) = self.threads.get(index) {
                    return self.queue_or_start_flag(PendingFlagIntent {
                        thread: ThreadIdentity::of(thread),
                        kind: FlagIntentKind::ToggleStar,
                    });
                }
            }
            Message::Delete(index) => {
                return self.dispatch(Message::Trash(index));
            }
            Message::RunFlagIntent(intent) => {
                return self.run_flag_intent(intent);
            }
            Message::Trash(index) => {
                if let Some(intent) = self.trash_intent_for_index(index) {
                    log::debug!(
                        "Trash: index={} thread_id={} source={} dest={}",
                        index,
                        intent.thread.thread_id,
                        intent.source.mailbox_id,
                        intent.dest.mailbox_id,
                    );
                    return self.queue_or_start_move(intent);
                }
                log::debug!("Trash: trash_intent_for_index({}) returned None", index);
            }
            Message::Archive(index) => {
                if let Some(intent) = self.archive_intent_for_index(index) {
                    return self.queue_or_start_move(intent);
                }
            }
            Message::RunMoveIntent(intent) => {
                return self.run_move_intent(intent);
            }
            Message::DragThreadToFolder {
                thread,
                source,
                dest,
            } => {
                self.folder_drag_target = None;

                // No-op if dragged onto the same folder
                if source == dest {
                    return Task::none();
                }

                // Prevent cross-account moves
                if source.account_id != dest.account_id {
                    self.status_message = "Cannot move messages between accounts".into();
                    return Task::none();
                }
                if thread.account_id != source.account_id || thread.mailbox_id != source.mailbox_id
                {
                    self.status_message = "Cannot move message: source identity mismatch".into();
                    return Task::none();
                }
                if !self.mailbox_belongs_to_account(&source.account_id, &source.mailbox_id)
                    || !self.mailbox_belongs_to_account(&dest.account_id, &dest.mailbox_id)
                {
                    self.status_message = "Cannot move message: mailbox no longer available".into();
                    return Task::none();
                }

                return self.queue_or_start_move(PendingMoveIntent {
                    thread,
                    source,
                    dest,
                });
            }
            Message::FolderDragEnter(i) => {
                self.folder_drag_target = Some(i);
            }
            Message::FolderDragLeave => {
                self.folder_drag_target = None;
            }
            Message::FlagOpComplete {
                thread,
                epoch,
                rollback,
                result,
            } => {
                if self.pending_flag_epochs.get(&thread).copied() != Some(epoch) {
                    self.stale_apply_drop_count = self.stale_apply_drop_count.saturating_add(1);
                    return Task::none();
                }
                self.pending_flag_epochs.remove(&thread);
                self.flag_in_flight_accounts.remove(&thread.account_id);

                let mut tasks: Vec<Task<Message>> = Vec::new();
                match result {
                    Ok(()) => self.clear_error_surface(),
                    Err(e) => {
                        log::error!("Flag operation failed: {}", e);
                        self.set_recoverable_action_error(RecoverableActionError {
                            action: ActionKind::Flag,
                            message: format!("Flag update failed: {}", e),
                            retry: RetryAction::Refresh,
                            email_id: None,
                            mailbox_id: Some(thread.mailbox_id.clone()),
                        });
                        self.phase = Phase::Error;

                        // Revert the optimistic change to the pre-op flags.
                        if let Some(row) = self.row_mut(&thread) {
                            row.apply_flag_changes(&rollback);
                        }

                        if let Some(idx) = self.account_index(&thread.account_id) {
                            tasks.push(self.handle_failure(idx, &e, Doing::Action));
                        }
                    }
                }
                if let Some(next) = self.pending_flag_intents.remove(&thread.account_id) {
                    tasks.push(self.dispatch(Message::RunFlagIntent(next)));
                }
                if tasks.is_empty() {
                    return Task::none();
                }
                return cosmic::task::batch(tasks);
            }
            Message::MoveOpComplete {
                thread,
                source,
                epoch,
                result,
            } => {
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
                        return self.try_run_next_move_intent_for(&source.account_id);
                    }
                    Err(e) => {
                        log::debug!(
                            "MoveOpComplete FAILED: thread_id={} from={} error={}",
                            thread.thread_id,
                            source.mailbox_id,
                            e,
                        );
                        if let Some((row, original_index)) =
                            self.pending_move_restore.remove(&thread)
                        {
                            self.restore_moved_thread(row, original_index);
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
                            tasks.push(self.handle_failure(idx, &e, Doing::Action));
                        }
                        tasks.push(self.try_run_next_move_intent_for(&source.account_id));
                        return cosmic::task::batch(tasks);
                    }
                }
            }
            _ => {}
        }
        Task::none()
    }

    fn try_run_next_flag_intent_for(&mut self, account_id: &str) -> Task<Message> {
        if let Some(next) = self.pending_flag_intents.remove(account_id) {
            return self.dispatch(Message::RunFlagIntent(next));
        }
        Task::none()
    }

    fn try_run_next_move_intent_for(&mut self, account_id: &str) -> Task<Message> {
        if let Some(next) = self.pending_move_intents.remove(account_id) {
            return self.dispatch(Message::RunMoveIntent(next));
        }
        Task::none()
    }

    fn queue_or_start_flag(&mut self, intent: PendingFlagIntent) -> Task<Message> {
        let account_id = intent.thread.account_id.clone();
        if self.flag_in_flight_accounts.contains(&account_id) {
            self.pending_flag_intents.insert(account_id, intent);
            self.status_message = "Flag update queued...".into();
            return Task::none();
        }
        self.dispatch(Message::RunFlagIntent(intent))
    }

    /// The listed row for `thread`, if it is still in the list.
    fn row_index(&self, thread: &ThreadIdentity) -> Option<usize> {
        self.threads
            .iter()
            .position(|t| ThreadIdentity::of(t) == *thread)
    }

    fn row_mut(&mut self, thread: &ThreadIdentity) -> Option<&mut ThreadSummary> {
        let index = self.row_index(thread)?;
        self.threads.get_mut(index)
    }

    fn run_flag_intent(&mut self, intent: PendingFlagIntent) -> Task<Message> {
        let identity = intent.thread.clone();
        let Some(index) = self.row_index(&identity) else {
            return self.try_run_next_flag_intent_for(&identity.account_id);
        };
        let Some(client) = self.client_for_account(&identity.account_id) else {
            self.status_message = "Flag update failed: account is offline".into();
            return self.try_run_next_flag_intent_for(&identity.account_id);
        };
        let Some(cache) = self.cache.clone() else {
            return self.try_run_next_flag_intent_for(&identity.account_id);
        };
        let thread = self.threads[index].clone();
        let op = match intent.kind {
            FlagIntentKind::ToggleRead => {
                let mark_read = thread.unread_count > 0;
                if !mark_read {
                    self.auto_read_suppressed = true;
                }
                FlagOp::SetSeen(mark_read)
            }
            FlagIntentKind::ToggleStar => FlagOp::SetFlagged(!thread.is_starred),
        };
        let mailbox = &thread.mailbox_id;
        if let Err(refused) = rights::check_flag(self.folders_of(&identity.account_id), mailbox, op)
        {
            self.status_message = refused.to_string();
            return self.try_run_next_flag_intent_for(&identity.account_id);
        }
        let changes = threads::thread_flag_changes(&thread, op);
        if changes.is_empty() {
            return self.try_run_next_flag_intent_for(&identity.account_id);
        }
        let rollback: Vec<_> = thread
            .mailbox_emails
            .iter()
            .filter(|e| changes.iter().any(|c| c.email_id == e.email_id))
            .cloned()
            .collect();
        self.threads[index].apply_flag_changes(&changes);

        self.flag_epoch = self.flag_epoch.saturating_add(1);
        let epoch = self.flag_epoch;
        self.pending_flag_epochs.insert(identity.clone(), epoch);
        self.flag_in_flight_accounts
            .insert(identity.account_id.clone());
        cosmic::task::future(async move {
            let result = threads::set_thread_flag(&client, &cache, &thread, op)
                .await
                .map_err(Failure::from);
            Message::FlagOpComplete {
                thread: identity,
                epoch,
                rollback,
                result,
            }
        })
    }

    fn queue_or_start_move(&mut self, intent: PendingMoveIntent) -> Task<Message> {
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

    fn run_move_intent(&mut self, intent: PendingMoveIntent) -> Task<Message> {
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
        let Some(removed) = self.remove_thread_optimistic(index) else {
            return self.try_run_next_move_intent_for(&source_account_id);
        };
        log::debug!(
            "Move dispatching: thread_id={} index={} from={} to={}",
            intent.thread.thread_id,
            index,
            intent.source.mailbox_id,
            intent.dest.mailbox_id,
        );
        self.pending_move_restore
            .insert(intent.thread.clone(), (removed.clone(), index));

        self.mutation_in_flight_accounts
            .insert(source_account_id.clone());
        self.mutation_epoch = self.mutation_epoch.saturating_add(1);
        let epoch = self.mutation_epoch;
        self.pending_move_epochs
            .insert(intent.thread.clone(), epoch);
        let PendingMoveIntent {
            thread,
            source,
            dest,
        } = intent;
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

    fn trash_intent_for_index(&mut self, index: usize) -> Option<PendingMoveIntent> {
        self.move_intent_for_index(index, "trash")
    }

    fn archive_intent_for_index(&mut self, index: usize) -> Option<PendingMoveIntent> {
        self.move_intent_for_index(index, "archive")
    }

    /// A failed move's row back in the list, selected: in a search, back in
    /// the results, which put it in its place.
    fn restore_moved_thread(&mut self, row: ThreadSummary, original_index: usize) {
        // Leaving a search drops its results, so these are the list's.
        if let Some(results) = &mut self.search.results {
            results.unhide_thread(&row.account_id, &row.thread_id);
            self.show_search_rows();
            self.selected_thread = self
                .threads
                .iter()
                .position(|t| t.account_id == row.account_id && t.thread_id == row.thread_id);
            return;
        }
        let insert_at = original_index.min(self.threads.len());
        self.threads.insert(insert_at, row);
        self.selected_thread = Some(insert_at);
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
