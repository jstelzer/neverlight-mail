//! Contacts (#179): each account's address books synced after its folders,
//! and compose's To and Cc suggesting from them while typing. Choosing one
//! (a click, or Enter for the first) fills in `Name <address>`.

use cosmic::app::Task;
use cosmic::widget;
use neverlight_mail_core::contacts::{self, Contact, ContactsSync};

use super::{AppModel, DraftMsg, Message};

/// How many suggestions a field shows.
const SHOWN: usize = 6;

/// A compose field that takes recipients.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RecipientField {
    #[default]
    To,
    Cc,
}

impl RecipientField {
    /// The field's input, to give it focus back after a choice.
    pub fn input_id(self) -> widget::Id {
        match self {
            RecipientField::To => widget::Id::new("compose-to"),
            RecipientField::Cc => widget::Id::new("compose-cc"),
        }
    }
}

#[derive(Debug, Clone)]
pub enum ContactsMsg {
    /// The contacts for what was typed in `field`, the `asked`th lookup.
    Found {
        field: RecipientField,
        asked: u64,
        found: Vec<Contact>,
    },
    /// The `n`th suggestion under `field` was chosen.
    Chose(RecipientField, usize),
}

/// What compose suggests, under one field at a time. `asked` counts
/// lookups, so an answer to an older one (typing went on) is dropped.
#[derive(Debug, Default)]
pub struct Suggestions {
    pub field: RecipientField,
    pub asked: u64,
    pub shown: Vec<Contact>,
}

impl Suggestions {
    /// The suggestions to show under `field`.
    pub fn under(&self, field: RecipientField) -> &[Contact] {
        match self.field == field {
            true => &self.shown,
            false => &[],
        }
    }
}

impl AppModel {
    /// After an account's folders sync: its address books, in the
    /// background. A failure is logged, and the cached contacts stay.
    pub(super) fn sync_contacts(&self, account_id: &str) -> Task<Message> {
        let Some(acct) = self.account_index(account_id).map(|i| &self.accounts[i]) else {
            return Task::none();
        };
        let (Some(client), Some(cache)) = (acct.client.clone(), self.cache.clone()) else {
            return Task::none();
        };
        let account_id = account_id.to_owned();
        cosmic::task::future(async move {
            match contacts::sync(&client, &cache, &account_id).await {
                Ok(ContactsSync::NotOffered) => {}
                Ok(ContactsSync::Synced { books, changed }) => {
                    log::debug!("Contacts for {account_id}: {books} books, {changed} changed");
                }
                Err(e) => log::warn!("Contacts sync for {account_id} failed: {e}"),
            }
            Message::Noop
        })
    }

    /// A recipient field changed: look up what's being typed in it.
    pub(super) fn suggest(&mut self, field: RecipientField) -> Task<Message> {
        let typed = contacts::typing(self.recipients(field)).to_owned();
        let s = &mut self.compose_suggestions;
        s.asked += 1;
        s.field = field;
        s.shown.clear();
        let asked = s.asked;
        let account = self.accounts.get(self.compose_account);
        let (Some(account), Some(cache)) = (account, self.cache.clone()) else {
            return Task::none();
        };
        if typed.is_empty() {
            return Task::none();
        }
        let account_id = account.config.id.clone();
        cosmic::task::future(async move {
            let found = cache
                .suggest_contacts(account_id, typed, SHOWN)
                .await
                .unwrap_or_else(|e| {
                    log::warn!("Contact lookup failed: {e}");
                    Vec::new()
                });
            Message::Contacts(ContactsMsg::Found {
                field,
                asked,
                found,
            })
        })
    }

    pub(super) fn handle_contacts(&mut self, msg: ContactsMsg) -> Task<Message> {
        match msg {
            ContactsMsg::Found {
                field,
                asked,
                found,
            } => {
                let s = &mut self.compose_suggestions;
                if s.asked == asked && s.field == field {
                    s.shown = found;
                }
                Task::none()
            }
            ContactsMsg::Chose(field, n) => {
                let Some(contact) = self.compose_suggestions.under(field).get(n).cloned() else {
                    return Task::none();
                };
                let filled = contacts::complete(self.recipients(field), &contact);
                self.clear_suggestions();
                let edited = match field {
                    RecipientField::To => self.update_compose_to(filled),
                    RecipientField::Cc => self.handle_draft(DraftMsg::CcChanged(filled)),
                };
                let id = field.input_id();
                Task::batch([
                    edited,
                    widget::text_input::focus(id.clone()),
                    widget::text_input::move_cursor_to_end(id),
                ])
            }
        }
    }

    /// Hide the suggestions, and drop any lookup still out.
    pub(super) fn clear_suggestions(&mut self) {
        let s = &mut self.compose_suggestions;
        s.asked += 1;
        s.shown.clear();
    }

    fn recipients(&self, field: RecipientField) -> &str {
        match field {
            RecipientField::To => &self.compose_to,
            RecipientField::Cc => self.compose_draft.cc(),
        }
    }
}

#[cfg(test)]
#[path = "contacts_tests.rs"]
mod tests;
