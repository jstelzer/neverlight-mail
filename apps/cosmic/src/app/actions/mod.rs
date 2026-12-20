mod moves;

use cosmic::app::Task;
use neverlight_mail_core::FlagOp;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::models::ThreadSummary;
use neverlight_mail_core::policy::Doing;
use neverlight_mail_core::{rights, threads};

use super::{
    ActionKind, AppModel, FlagIntentKind, Message, PendingFlagIntent, PendingMoveIntent, Phase,
    RecoverableActionError, RetryAction, ThreadIdentity,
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
                            self.accounts[idx].new_mail.failed();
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
            } => return self.move_complete(thread, source, epoch, result),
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
        // Marked unread here isn't new mail (#329).
        if let FlagOp::SetSeen(seen) = op
            && let Some(idx) = self.account_index(&identity.account_id)
        {
            let watch = &mut self.accounts[idx].new_mail;
            match seen {
                true => watch.removed(&thread.mailbox_id, changes.len() as u32),
                false => watch.added(&thread.mailbox_id, changes.len() as u32),
            }
        }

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
}
