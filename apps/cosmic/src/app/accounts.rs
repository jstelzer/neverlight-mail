use cosmic::app::Task;

use neverlight_mail_core::client::JmapClient;
use neverlight_mail_core::config::{self, ConfigNeedsInput};
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::models::Folder;
use neverlight_mail_core::policy::{self, Doing, Response, Urgency};
use neverlight_mail_core::setup::SetupModel;

use super::{AppModel, Message, Phase};

/// The account's Inbox: by its role, since its name can be localized
/// (#385); by name only among folders with no role.
pub(super) fn inbox_index(folders: &[Folder]) -> Option<usize> {
    folders
        .iter()
        .position(|f| f.role.as_deref() == Some("inbox"))
        .or_else(|| {
            folders
                .iter()
                .position(|f| f.role.is_none() && f.path.eq_ignore_ascii_case("INBOX"))
        })
}

fn revalidated_selected_folder_index(
    selected_mailbox_id: Option<&str>,
    selected_folder_index: Option<usize>,
    folders: &[Folder],
) -> (Option<usize>, Option<String>, bool) {
    let canonical_id = selected_mailbox_id.map(|s| s.to_string()).or_else(|| {
        selected_folder_index.and_then(|idx| folders.get(idx).map(|f| f.mailbox_id.clone()))
    });
    let Some(ref id) = canonical_id else {
        return (selected_folder_index, None, false);
    };
    if let Some(folder_idx) = folders.iter().position(|f| f.mailbox_id == *id) {
        return (Some(folder_idx), Some(id.clone()), false);
    }
    (None, None, true)
}

impl AppModel {
    fn clear_active_selection(&mut self) {
        self.active_account = None;
        self.selected_folder = None;
        self.selected_mailbox_id = None;
        self.selected_folder_evicted = false;
        self.clear_selected_folder_projection();
    }

    pub(super) fn select_default_folder_for_account(
        &mut self,
        account_idx: usize,
    ) -> Task<Message> {
        let Some(acct) = self.accounts.get(account_idx) else {
            return Task::none();
        };
        let folder_idx =
            inbox_index(&acct.folders).or_else(|| (!acct.folders.is_empty()).then_some(0));

        self.active_account = Some(account_idx);
        if let Some(folder_idx) = folder_idx {
            self.selected_folder = Some(folder_idx);
            self.selected_mailbox_id = Some(acct.folders[folder_idx].mailbox_id.clone());
            self.selected_folder_evicted = false;
            return self.dispatch(Message::SelectFolder(account_idx, folder_idx));
        }

        self.selected_folder = None;
        self.selected_mailbox_id = None;
        self.selected_folder_evicted = false;
        self.clear_selected_folder_projection();
        Task::none()
    }

    fn delete_account_now(&mut self, id: &str) -> Task<Message> {
        let Some(idx) = self.account_index(id) else {
            return Task::none();
        };

        // Removes only this entry, and its credential (app password or
        // OAuth refresh token); the other accounts' entries stay as they are.
        if let Err(e) = neverlight_mail_core::config::remove_account(id) {
            self.set_status_error(format!("Failed to remove account from config: {e}"));
            return Task::none();
        }
        let removed = self.accounts.remove(idx);
        let removed_id = removed.config.id.clone();
        // So are its sorting rules, if it held them (#339).
        self.rules.looks.forget(&removed_id);
        self.settle_rules();
        // Its trusted senders go with it (#215).
        if self.prefs.trusted_senders.remove(&removed_id).is_some()
            && let Err(e) = self
                .prefs
                .save(neverlight_mail_core::config::Client::Cosmic)
        {
            log::warn!("Failed to forget the removed account's trusted senders: {e}");
        }

        // Keep compose account index valid.
        if self.accounts.is_empty() {
            self.compose_account = 0;
        } else if self.compose_account >= self.accounts.len() {
            self.compose_account = self.accounts.len() - 1;
        }
        self.refresh_compose_cache();

        // Adjust active account selection.
        let mut follow_up = Task::none();
        if self.accounts.is_empty() {
            self.clear_active_selection();
        } else if let Some(active) = self.active_account {
            if active == idx {
                let next_idx = idx.min(self.accounts.len() - 1);
                follow_up = self.select_default_folder_for_account(next_idx);
            } else if active > idx {
                self.active_account = Some(active - 1);
                self.revalidate_selected_folder();
            }
        }

        self.status_message = "Account removed".into();

        // Clean up cached data for removed account
        let mut tasks = vec![follow_up];
        if let Some(cache) = &self.cache {
            let cache = cache.clone();
            tasks.push(cosmic::task::future(async move {
                if let Err(e) = config::clean_removed(&cache, &removed_id).await {
                    // The next start tries again.
                    log::warn!("Failed to clean cache for removed account: {}", e);
                }
                Message::Noop
            }));
        }
        cosmic::task::batch(tasks)
    }

    pub(super) fn mailbox_belongs_to_account(&self, account_id: &str, mailbox_id: &str) -> bool {
        self.account_index(account_id)
            .and_then(|idx| self.accounts.get(idx))
            .is_some_and(|a| a.folders.iter().any(|f| f.mailbox_id == mailbox_id))
    }

    fn clear_selected_folder_projection(&mut self) {
        self.threads.clear();
        self.selected_thread = None;
        self.list_end = super::ListEnd::End;
        self.clear_conversation();
    }

    /// Keep selected folder anchored to canonical mailbox ID after any folder snapshot apply.
    pub(super) fn revalidate_selected_folder(&mut self) {
        let Some(active_idx) = self.active_account else {
            self.selected_folder = None;
            self.selected_mailbox_id = None;
            self.selected_folder_evicted = false;
            return;
        };
        let Some(active) = self.accounts.get(active_idx) else {
            self.selected_folder = None;
            self.selected_mailbox_id = None;
            self.selected_folder_evicted = true;
            self.clear_selected_folder_projection();
            self.status_message = "Selected folder evicted (account missing)".into();
            self.phase = Phase::Idle;
            return;
        };

        let canonical_id = self.selected_mailbox_id.clone().or_else(|| {
            self.selected_folder
                .and_then(|fi| active.folders.get(fi))
                .map(|f| f.mailbox_id.clone())
        });

        let Some(ref id) = canonical_id else {
            self.selected_folder_evicted = false;
            return;
        };
        let (folder_idx, mailbox_id, evicted) =
            revalidated_selected_folder_index(Some(id), self.selected_folder, &active.folders);
        self.selected_folder = folder_idx;
        self.selected_mailbox_id = mailbox_id;
        self.selected_folder_evicted = evicted;
        if evicted {
            self.clear_selected_folder_projection();
            self.status_message = "Selected folder no longer exists; selection cleared".into();
            self.phase = Phase::Idle;
        }
    }

    /// Get the client for an explicit account ID.
    pub(super) fn client_for_account(&self, account_id: &str) -> Option<JmapClient> {
        self.account_index(account_id)
            .and_then(|i| self.accounts[i].client.clone())
    }

    /// Get the active account's ID, or empty string.
    pub(super) fn active_account_id(&self) -> String {
        self.active_account
            .and_then(|i| self.accounts.get(i))
            .map(|a| a.config.id.clone())
            .unwrap_or_default()
    }

    /// Get the active account's client.
    pub(super) fn active_client(&self) -> Option<JmapClient> {
        self.active_account
            .and_then(|i| self.accounts.get(i))
            .and_then(|a| a.client.clone())
    }

    /// Find account index by ID.
    /// The account's folders; none if it's gone.
    pub(super) fn folders_of(&self, account_id: &str) -> &[Folder] {
        self.account_index(account_id)
            .map_or(&[], |i| self.accounts[i].folders.as_slice())
    }

    pub(super) fn account_index(&self, account_id: &str) -> Option<usize> {
        self.accounts.iter().position(|a| a.config.id == account_id)
    }

    /// Do what a failure calls for (core policy, #17). The caller has
    /// already shown it and rolled back what it changed.
    pub(super) fn handle_failure(
        &mut self,
        account_idx: usize,
        failure: &Failure,
        doing: Doing,
    ) -> Task<Message> {
        let Some(acct) = self.accounts.get_mut(account_idx) else {
            return Task::none();
        };
        acct.last_error = Some(failure.message.clone());
        match policy::respond(failure.recovery, doing) {
            Response::Reconnect => {
                acct.client = None;
                acct.conn_state = super::ConnectionState::Error(failure.message.clone());
                acct.reconnect_attempts = acct.reconnect_attempts.saturating_add(1);
                let delay = policy::reconnect_delay(acct.reconnect_attempts);
                log::warn!(
                    "Reconnecting '{}' in {}s after a {doing:?} failure: {failure}",
                    acct.config.label,
                    delay.as_secs(),
                );
                let aid = acct.config.id.clone();
                cosmic::task::future(async move {
                    tokio::time::sleep(delay).await;
                    Message::ForceReconnect(aid)
                })
            }
            Response::PromptCredentials => {
                // Stop retrying: only a new credential helps.
                log::error!("Sign-in rejected for '{}': {failure}", acct.config.label);
                acct.client = None;
                acct.conn_state = super::ConnectionState::Error(failure.message.clone());
                if self.setup_model.is_none()
                    && let Some(needs) =
                        neverlight_mail_core::setup::needs_input_after_connect_error(
                            &self.accounts[account_idx].config,
                            failure,
                        )
                {
                    let mut model = SetupModel::from_config_needs(&needs);
                    if model.question().is_none() {
                        model.error = Some(format!("Sign-in rejected: {failure}"));
                    }
                    self.setup_model = Some(model);
                }
                Task::none()
            }
            Response::Resync => self.dispatch(Message::Refresh(Urgency::Forced)),
            // Shown by the caller; the session stays, and the sync is tried
            // again after a wait, unless a refresh gets there first (#146).
            Response::RetryLater => {
                let retry = acct.sync_retry.failed();
                log::info!(
                    "Retrying the sync of '{}' in {}s: {failure}",
                    acct.config.label,
                    retry.after.as_secs()
                );
                let aid = acct.config.id.clone();
                cosmic::task::future(async move {
                    tokio::time::sleep(retry.after).await;
                    Message::SyncRetry(aid, retry.ticket)
                })
            }
            // Shown by the caller; retrying won't help.
            Response::Report => Task::none(),
        }
    }

    /// Refresh the cached compose labels (account labels + from addresses)
    /// so dialog() can borrow them with &self lifetime.
    pub(super) fn refresh_compose_cache(&mut self) {
        self.compose_account_labels = self
            .accounts
            .iter()
            .map(|a| a.config.label.clone())
            .collect();
        // The address last sent from first, so index 0 is a new message's
        // From (#152); Send as until the first drain has loaded them.
        self.compose_cached_from = self
            .accounts
            .get(self.compose_account)
            .map(|a| match a.senders.is_empty() {
                true => a.config.email_addresses.clone(),
                false => a.senders.clone(),
            })
            .unwrap_or_default();
    }

    /// Handle account management messages (add/edit/remove/collapse).
    pub(super) fn handle_account_management(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::AccountAdd => {
                self.setup_model =
                    Some(SetupModel::from_config_needs(&ConfigNeedsInput::FullSetup));
                self.setup_password_visible = false;
            }
            Message::RequestDeleteAccount(ref id) => {
                self.confirm_delete_account_id = Some(id.clone());
            }
            Message::CancelDeleteAccount => {
                self.confirm_delete_account_id = None;
            }
            Message::ConfirmDeleteAccount => {
                let Some(id) = self.confirm_delete_account_id.take() else {
                    return Task::none();
                };
                self.setup_model = None;
                return self.delete_account_now(&id);
            }
            Message::AccountEdit(ref id) => {
                if let Some(acct) = self.accounts.iter().find(|a| &a.config.id == id) {
                    use neverlight_mail_core::config::AuthMethod;
                    use neverlight_mail_core::setup::{SetupFields, SignsIn};
                    self.setup_model = Some(SetupModel::for_edit(
                        id.clone(),
                        SetupFields {
                            label: acct.config.label.clone(),
                            jmap_url: acct.config.jmap_url.clone(),
                            username: acct.config.username.clone(),
                            email: acct.config.email_addresses.join(", "),
                            history_sync: acct.config.history_sync,
                            signs_in: match acct.config.auth {
                                AuthMethod::OAuth { .. } => SignsIn::Browser,
                                AuthMethod::AppPassword { .. } => SignsIn::Token,
                            },
                        },
                    ));
                    self.setup_password_visible = false;
                }
            }
            Message::ToggleAccountCollapse(idx) => {
                if let Some(acct) = self.accounts.get_mut(idx) {
                    acct.collapsed = !acct.collapsed;
                }
            }
            _ => {}
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::{inbox_index, revalidated_selected_folder_index};
    use neverlight_mail_core::models::Folder;

    fn folder(mailbox_id: &str, name: &str) -> Folder {
        Folder {
            parent_id: None,
            rights: Default::default(),
            mailbox_id: mailbox_id.to_string(),
            path: name.to_string(),
            name: name.to_string(),
            role: None,
            sort_order: 0,
            unread_count: 0,
            total_count: 0,
        }
    }

    #[test]
    fn the_inbox_is_found_by_role_whatever_its_name() {
        let mut inbox = folder("M1", "Posteingang");
        inbox.role = Some("inbox".into());
        let named = folder("M2", "INBOX");
        assert_eq!(inbox_index(&[named.clone(), inbox]), Some(1));
        assert_eq!(inbox_index(&[folder("M3", "Sent"), named]), Some(1));
        let mut archive = folder("M4", "Inbox");
        archive.role = Some("archive".into());
        assert_eq!(inbox_index(&[archive]), None);
    }

    #[test]
    fn revalidation_keeps_selection_when_mailbox_still_exists() {
        let folders = vec![folder("M11", "INBOX"), folder("M22", "Archive")];
        let (idx, id, evicted) = revalidated_selected_folder_index(Some("M22"), Some(0), &folders);
        assert_eq!(idx, Some(1));
        assert_eq!(id.as_deref(), Some("M22"));
        assert!(!evicted);
    }

    #[test]
    fn revalidation_evicts_selection_when_mailbox_missing() {
        let folders = vec![folder("M11", "INBOX"), folder("M33", "Sent")];
        let (idx, id, evicted) = revalidated_selected_folder_index(Some("M22"), Some(0), &folders);
        assert_eq!(idx, None);
        assert_eq!(id, None);
        assert!(evicted);
    }

    #[test]
    fn revalidation_derives_id_from_index_when_id_not_set() {
        let folders = vec![folder("M11", "INBOX"), folder("M22", "Archive")];
        let (idx, id, evicted) = revalidated_selected_folder_index(None, Some(1), &folders);
        assert_eq!(idx, Some(1));
        assert_eq!(id.as_deref(), Some("M22"));
        assert!(!evicted);
    }
}
