//! Editing a masked address's site and note (#250, core
//! `masked_email::edit`): the row's fields, filled in with what the address
//! has, sent to the server; the list shows and caches what was saved.

use cosmic::app::Task;
use neverlight_mail_core::error::Failure;
use neverlight_mail_core::masked_email::{self, Purpose};
use neverlight_mail_core::policy::Doing;

use super::{Editing, MaskedEmails, MaskedMsg, Sending};
use crate::app::{AppModel, Message};

impl AppModel {
    /// Open the address's fields; any other edit, unsaved, closes.
    pub(super) fn start_masked_edit(&mut self, id: &str) -> Task<Message> {
        let Some(dialog) = self.masked_dialog.as_mut() else {
            return Task::none();
        };
        if dialog
            .editing
            .as_ref()
            .is_some_and(|e| e.sending == Sending::Yes)
        {
            return Task::none();
        }
        let Some(idx) = self
            .accounts
            .iter()
            .position(|a| a.config.id == dialog.account_id)
        else {
            return Task::none();
        };
        let Some(address) = self.accounts[idx].masked.list().iter().find(|m| m.id == id) else {
            return Task::none();
        };
        dialog.editing = Some(Editing {
            id: address.id.clone(),
            site: address.typed_site(),
            note: address.description.clone(),
            sending: Sending::No,
        });
        dialog.error = None;
        Task::none()
    }

    pub(super) fn type_masked_edit(&mut self, typed: impl FnOnce(&mut Editing)) -> Task<Message> {
        let editing = self.masked_dialog.as_mut().and_then(|d| d.editing.as_mut());
        if let Some(editing) = editing.filter(|e| e.sending == Sending::No) {
            typed(editing);
        }
        Task::none()
    }

    pub(super) fn save_masked_edit(&mut self) -> Task<Message> {
        let Some(dialog) = self.masked_dialog.as_mut() else {
            return Task::none();
        };
        let Some(editing) = dialog.editing.as_mut().filter(|e| e.sending == Sending::No) else {
            return Task::none();
        };
        let purpose = match Purpose::typed(&editing.site, &editing.note) {
            Ok(purpose) => purpose,
            Err(why) => {
                dialog.error = Some(why.to_string());
                return Task::none();
            }
        };
        let (account_id, id) = (dialog.account_id.clone(), editing.id.clone());
        let Some(client) = self.client_for_account(&account_id) else {
            if let Some(dialog) = self.masked_dialog.as_mut() {
                dialog.error = Some("The account isn't connected".into());
            }
            return Task::none();
        };
        if let Some(dialog) = self.masked_dialog.as_mut() {
            dialog.error = None;
            if let Some(editing) = dialog.editing.as_mut() {
                editing.sending = Sending::Yes;
            }
        }
        cosmic::task::future(async move {
            let (result, failure) = match masked_email::edit(&client, &id, &purpose).await {
                Ok(()) => (Ok(purpose), None),
                Err(masked_email::MaskedEmailError::Server(e)) => {
                    let failure = Failure::from(e);
                    (Err(failure.to_string()), Some(failure))
                }
                Err(refused) => (Err(refused.to_string()), None),
            };
            Message::MaskedEmail(MaskedMsg::Edited {
                account_id,
                id,
                result,
                failure,
            })
        })
    }

    /// An edit the server took: its fields close, and the address shows
    /// and is cached with its new site and note. On a failure the fields
    /// stay as typed, to try again.
    pub(super) fn masked_email_edited(
        &mut self,
        account_id: String,
        id: &str,
        result: Result<Purpose, String>,
        failure: Option<Failure>,
    ) -> Task<Message> {
        let Some(idx) = self.account_index(&account_id) else {
            return Task::none();
        };
        let editing_it = self
            .masked_dialog
            .as_mut()
            .filter(|d| d.account_id == account_id)
            .filter(|d| d.editing.as_ref().is_some_and(|e| e.id == id));
        let purpose = match result {
            Ok(purpose) => purpose,
            Err(why) => {
                if let Some(dialog) = editing_it {
                    if let Some(editing) = dialog.editing.as_mut() {
                        editing.sending = Sending::No;
                    }
                    dialog.error = Some(format!("Couldn't save it: {why}"));
                }
                return match failure {
                    Some(failure) => self.handle_failure(idx, &failure, Doing::Action),
                    None => Task::none(),
                };
            }
        };
        if let Some(dialog) = editing_it {
            dialog.editing = None;
        }
        // A read sent before this is stale (#256).
        self.accounts[idx].masked_reads.changed();
        let MaskedEmails::Known(list) = &mut self.accounts[idx].masked else {
            return Task::none();
        };
        let Some(address) = list.iter_mut().find(|m| m.id == id) else {
            return Task::none();
        };
        *address = address.with_purpose(&purpose);
        let site = address.site().unwrap_or("no site given");
        self.status_message = format!("Saved {}: {site}", address.email);
        let (Some(cache), list) = (self.cache.clone(), list.clone()) else {
            return Task::none();
        };
        cosmic::task::future(async move {
            if let Err(e) = cache.save_masked_emails(account_id, list).await {
                log::warn!("Caching masked addresses failed: {e}");
            }
            Message::Noop
        })
    }
}

#[cfg(test)]
#[path = "edit_tests.rs"]
mod tests;
