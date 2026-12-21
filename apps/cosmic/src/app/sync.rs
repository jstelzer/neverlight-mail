//! Sync dispatcher — routes sync-related messages to handler methods.
//!
//! Pure helper functions and the thin `handle_sync` dispatcher live here.
//! Handler implementations live in `sync_apply.rs`.

use cosmic::app::Task;
use std::time::Instant;

use neverlight_mail_core::policy::{Doing, Urgency};

use super::{AppModel, ListLoad, Message};

/// The list a page result was loaded for.
struct ListContext<'a> {
    epoch: u64,
    account_id: Option<&'a str>,
    mailbox_id: Option<&'a str>,
}

fn should_apply_page(current: &ListContext<'_>, incoming: &ListContext<'_>) -> bool {
    current.epoch == incoming.epoch
        && current.account_id == incoming.account_id
        && current.mailbox_id == incoming.mailbox_id
}

pub(super) fn mark_refresh_account_complete(
    outstanding: &mut std::collections::HashSet<String>,
    account_id: &str,
) -> bool {
    outstanding.remove(account_id);
    outstanding.is_empty()
}

impl AppModel {
    pub(super) fn handle_sync(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::CachedFoldersLoaded {
                account_id,
                result: Ok(folders),
            } => {
                let outbox = self.list_outbox(&account_id);
                return Task::batch([self.handle_cached_folders_ok(account_id, folders), outbox]);
            }
            Message::CachedFoldersLoaded { result: Err(e), .. } => {
                log::warn!("Failed to load cached folders: {}", e);
            }

            Message::ThreadsLoaded {
                account_id,
                mailbox_id,
                load,
                epoch,
                result,
            } => {
                let active_account_id = self
                    .active_account
                    .and_then(|i| self.accounts.get(i))
                    .map(|a| a.config.id.clone());
                let active_mailbox_id = self.selected_mailbox();
                let current = ListContext {
                    epoch: self.folder_epoch,
                    account_id: active_account_id.as_deref(),
                    mailbox_id: active_mailbox_id.as_deref(),
                };
                let incoming = ListContext {
                    epoch,
                    account_id: Some(account_id.as_str()),
                    mailbox_id: Some(mailbox_id.as_str()),
                };
                if !should_apply_page(&current, &incoming) {
                    self.stale_apply_drop_count = self.stale_apply_drop_count.saturating_add(1);
                    return Task::none();
                }
                self.folder_abort = None;
                match (load, result) {
                    (ListLoad::First, Ok((threads, end))) => {
                        // The cache's first page only fills an empty list; the
                        // synced page replaces it.
                        if self.threads.is_empty() && !threads.is_empty() {
                            self.status_message = format!("{} conversations", threads.len());
                            self.replace_threads(threads, end.into());
                        }
                    }
                    (ListLoad::After(after), Ok((page, end))) => {
                        self.append_threads(&after, page, end.into());
                    }
                    (ListLoad::First, Err(e)) => {
                        log::warn!("Failed to load cached threads: {}", e);
                    }
                    (ListLoad::After(_), Err(e)) => {
                        self.list_end = super::ListEnd::End;
                        self.set_status_error(format!("Load more failed: {e}"));
                        if let Some(idx) = self.account_index(&account_id) {
                            return self.handle_failure(idx, &e, Doing::Sync);
                        }
                    }
                }
            }

            Message::AccountConnected {
                account_id,
                result: Ok(client),
            } => {
                return self.handle_account_connected_ok(account_id, client);
            }
            Message::AccountConnected {
                account_id,
                result: Err(e),
            } => {
                return self.handle_account_connected_err(account_id, e);
            }

            Message::SyncFoldersComplete {
                account_id,
                epoch,
                result: Ok(folders),
            } => {
                let applied = self.handle_sync_folders_ok(account_id.clone(), epoch, folders);
                // With the folders in, push drafts saved offline or before the
                // app quit, send what waits in the outbox (#11), and read the
                // auto-reply for the sidebar (#178) and the masked addresses
                // (#177), and sync the address books (#179). Look for the
                // sorting rules, and sort this account's new mail unless the
                // selected folder's sync does (#339).
                return Task::batch([
                    self.look_for_rules(&account_id),
                    self.sort_new_mail(&account_id),
                    applied,
                    self.push_pending_drafts(&account_id),
                    self.drain_outbox(&account_id),
                    self.check_auto_reply(&account_id),
                    self.check_masked_email(&account_id),
                    self.sync_contacts(&account_id),
                ]);
            }
            Message::SyncFoldersComplete {
                account_id,
                epoch,
                result: Err(e),
            } => {
                return self.handle_sync_folders_err(account_id, epoch, e);
            }

            Message::SyncMessagesComplete {
                account_id,
                mailbox_id,
                epoch,
                sorted,
                result,
            } => {
                self.report_sorting(&account_id, sorted);
                return match result {
                    Ok(page) => self.handle_sync_messages_ok(account_id, mailbox_id, epoch, page),
                    Err(e) => self.handle_sync_messages_err(&account_id, epoch, &e),
                };
            }

            Message::SelectFolder(acct_idx, folder_idx) => {
                self.outbox.close();
                // Going to a folder leaves a search.
                self.leave_search();
                return self.handle_select_folder(acct_idx, folder_idx);
            }

            Message::LoadMoreThreads => {
                return self.handle_load_more_threads();
            }

            Message::Refresh(urgency) => {
                return self.handle_refresh(urgency);
            }

            Message::RefreshWatchdog(ticket) => {
                // Still running and past its time: a forced request restarts it.
                if self.refresh_gate.running() == Some(ticket)
                    && self.refresh_gate.is_stuck(Instant::now())
                {
                    return self.handle_refresh(Urgency::Forced);
                }
            }

            Message::ForceReconnect(ref account_id) => {
                return self.handle_force_reconnect(account_id);
            }

            _ => {}
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::{ListContext, mark_refresh_account_complete, should_apply_page};
    use std::collections::HashSet;

    fn ctx<'a>(
        epoch: u64,
        account_id: Option<&'a str>,
        mailbox_id: Option<&'a str>,
    ) -> ListContext<'a> {
        ListContext {
            epoch,
            account_id,
            mailbox_id,
        }
    }

    #[test]
    fn page_applies_when_epoch_and_context_match() {
        let current = ctx(3, Some("acct-1"), Some("mbox-42"));
        let incoming = ctx(3, Some("acct-1"), Some("mbox-42"));
        assert!(should_apply_page(&current, &incoming));
    }

    #[test]
    fn page_drops_on_epoch_mismatch() {
        let current = ctx(3, Some("acct-1"), Some("mbox-42"));
        let incoming = ctx(2, Some("acct-1"), Some("mbox-42"));
        assert!(!should_apply_page(&current, &incoming));
    }

    #[test]
    fn page_drops_on_account_or_mailbox_mismatch() {
        let base = ctx(3, Some("acct-1"), Some("mbox-42"));
        let wrong_account = ctx(3, Some("acct-2"), Some("mbox-42"));
        assert!(!should_apply_page(&wrong_account, &base));
        let wrong_mailbox = ctx(3, Some("acct-1"), Some("mbox-7"));
        assert!(!should_apply_page(&wrong_mailbox, &base));
    }

    #[test]
    fn refresh_completion_drains_outstanding_accounts() {
        let mut outstanding: HashSet<String> = ["acct-a".to_string(), "acct-b".to_string()]
            .into_iter()
            .collect();
        assert!(!mark_refresh_account_complete(&mut outstanding, "acct-a"));
        assert_eq!(outstanding.len(), 1);
        assert!(mark_refresh_account_complete(&mut outstanding, "acct-b"));
        assert!(outstanding.is_empty());
    }
}
