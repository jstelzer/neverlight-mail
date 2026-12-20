use neverlight_mail_core::FlagOp;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::models::ThreadSummary;
use neverlight_mail_core::{rights, threads};

use super::{AccountLane, App, BgResult};

impl App {
    /// Mark the selected thread read, or unread if it has nothing unread. A
    /// pending mark-read wait is dropped: this is the answer now.
    pub(super) fn toggle_read(&mut self) {
        self.cancel_mark_read();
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
        if let Err(refused) = rights::check_flag(folders, &thread.mailbox_id, op) {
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
        // Marked unread here isn't new mail (#328).
        if let FlagOp::SetSeen(seen) = op {
            let watch = &mut self.accounts[account_idx].news.watch;
            match seen {
                true => watch.removed(&thread.mailbox_id, changes.len() as u32),
                false => watch.added(&thread.mailbox_id, changes.len() as u32),
            }
        }

        let account_id = thread.account_id.clone();
        let cache = self.cache.clone();
        let tx = self.bg_tx.clone();
        self.queue_account_lane(&account_id, AccountLane::Flag, async move {
            let result = threads::set_thread_flag(&client, &cache, &thread, op)
                .await
                .map_err(Failure::from);
            let _ = tx.send(BgResult::FlagOp {
                account_id: thread.account_id.clone(),
                thread_id: thread.thread_id.clone(),
                rollback,
                result,
            });
        });
    }

    /// Move the selected thread's emails in this mailbox to the folder with
    /// `target_role`.
    pub(super) fn move_to_folder(&mut self, target_role: &str) {
        let (account_idx, dest_mailbox_id) = match self.move_destination(target_role) {
            Ok(Some(found)) => found,
            Ok(None) => return,
            Err(refused) => {
                self.status = refused;
                return;
            }
        };
        self.move_selected(account_idx, dest_mailbox_id, target_role.to_string());
    }

    /// Move the selected thread, of account `account_idx`, to that
    /// account's `dest_mailbox_id`, shown as `destination_name`.
    pub(super) fn move_selected(
        &mut self,
        account_idx: usize,
        dest_mailbox_id: String,
        destination_name: String,
    ) {
        let acct = &self.accounts[account_idx];
        let Some(client) = acct.client.clone() else {
            self.status = format!("{} isn't connected", acct.config.label);
            return;
        };

        let moved = self.remove_selected();
        let thread = moved.thread.clone();
        // Not new mail when the next folder sync counts it there (#328).
        let watch = &mut self.accounts[account_idx].news.watch;
        watch.removed(&thread.mailbox_id, thread.unread_count);
        watch.added(&dest_mailbox_id, thread.unread_count);

        let account_id = thread.account_id.clone();
        let cache = self.cache.clone();
        let tx = self.bg_tx.clone();
        self.queue_account_lane(&account_id, AccountLane::Mutation, async move {
            let result = threads::move_thread(&client, &cache, &thread, &dest_mailbox_id)
                .await
                .map_err(Failure::from);
            let _ = tx.send(BgResult::MoveOp {
                account_id: thread.account_id.clone(),
                destination_name,
                thread: Box::new(result.is_err().then_some(moved)),
                result,
            });
        });
    }

    /// Where the selected thread moves for `target_role`: its account and
    /// that account's folder with the role, the rights checked. `None` with
    /// nothing selected; `Err` says why not.
    pub(super) fn move_destination(
        &self,
        target_role: &str,
    ) -> Result<Option<(usize, String)>, String> {
        let Some((account_idx, selected)) = self.selected_with_account() else {
            return Ok(None);
        };
        // The thread's own account's folders: an in:all result can be
        // another account's than the active one (#237).
        let folders = &self.accounts[account_idx].folders;
        let Some(dest_mailbox_id) =
            neverlight_mail_core::mailbox::find_by_role(folders, target_role)
        else {
            return Err(format!("No {target_role} folder found"));
        };
        rights::check_move(folders, &selected.mailbox_id, &dest_mailbox_id)
            .map_err(|refused| refused.to_string())?;
        Ok(Some((account_idx, dest_mailbox_id)))
    }

    /// The selected thread out of the list, for a move: out of the search's
    /// rows too, so the rest keep their own snippets (#236).
    pub(super) fn remove_selected(&mut self) -> MovedRow {
        let from = self.shown_list();
        let idx = self.selected_thread;
        let thread = self.threads.remove(idx);
        if let Some(results) = self.search.as_mut().and_then(|s| s.results.as_mut()) {
            results.hide_thread(&thread.account_id, &thread.thread_id);
        }
        if self.selected_thread >= self.threads.len() && !self.threads.is_empty() {
            self.selected_thread = self.threads.len() - 1;
        }
        if self.open_thread.as_deref() == Some(thread.thread_id.as_str()) {
            self.close_conversation();
        }
        MovedRow {
            from,
            index: idx,
            thread,
        }
    }

    /// The list on screen, as `ui` picks it: the Outbox (`None`, its rows
    /// aren't threads), else the search's results, else a folder's threads.
    pub(super) fn shown_list(&self) -> Option<ShownList> {
        if self.in_outbox() {
            return None;
        }
        if self.search.is_some() {
            return Some(ShownList::Search);
        }
        Some(ShownList::Folder {
            account_id: self.active_account_id(),
            mailbox_id: self.selected_mailbox_id()?,
        })
    }

    /// A failed move's row, back in the list it came from, selected. If
    /// that list isn't on screen any more, nothing: the one that is shows
    /// the thread where it is, which the failure left it. A reload while
    /// the move was out may have listed it already: then it's selected,
    /// not listed twice.
    pub(super) fn restore_moved(&mut self, moved: MovedRow) {
        let MovedRow {
            from,
            index,
            thread,
        } = moved;
        if from.is_none() || from != self.shown_list() {
            return;
        }
        match self.search.as_mut().and_then(|s| s.results.as_mut()) {
            // The results put it back in its place.
            Some(results) => {
                results.unhide_thread(&thread.account_id, &thread.thread_id);
                self.show_search_rows();
            }
            None => {
                if self.thread_position(&thread).is_none() {
                    let insert_at = index.min(self.threads.len());
                    self.threads.insert(insert_at, thread.clone());
                }
            }
        }
        if let Some(at) = self.thread_position(&thread) {
            self.selected_thread = at;
        }
    }

    pub(super) fn thread_position(&self, thread: &ThreadSummary) -> Option<usize> {
        self.threads
            .iter()
            .position(|t| t.account_id == thread.account_id && t.thread_id == thread.thread_id)
    }
}

/// A row taken out of the list for a move, and the list it came from: a
/// failed move puts it back only there.
#[derive(Debug, Clone)]
pub struct MovedRow {
    pub from: Option<ShownList>,
    /// Its place in that list.
    pub index: usize,
    pub thread: ThreadSummary,
}

/// Which list is on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShownList {
    Search,
    Folder {
        account_id: String,
        mailbox_id: String,
    },
}

#[cfg(test)]
#[path = "actions_tests.rs"]
mod tests;
