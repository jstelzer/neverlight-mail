//! Contacts (#179): each account's address books synced after its folders,
//! and compose's To and Cc suggesting from them while typing. Choosing one
//! (a click, or Enter for the first) fills in `Name <address>`. book.rs:
//! the address book dialog, names and addresses, to look one up and write.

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
    Bcc,
}

impl RecipientField {
    /// The field's input, to give it focus back after a choice.
    pub fn input_id(self) -> widget::Id {
        match self {
            RecipientField::To => widget::Id::new("compose-to"),
            RecipientField::Cc => widget::Id::new("compose-cc"),
            RecipientField::Bcc => widget::Id::new("compose-bcc"),
        }
    }
}

/// An account's address book sync. Folder syncs come close together at
/// startup; each starting its own would fetch every book again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactsSyncing {
    Idle,
    Running,
}

#[derive(Debug, Clone)]
pub enum ContactsMsg {
    /// An account's sync ended (logged already).
    Synced(String),
    /// The contacts for what was typed in `field`, the `asked`th lookup.
    Found {
        field: RecipientField,
        asked: u64,
        found: Vec<Contact>,
    },
    /// The `n`th suggestion under `field` was chosen.
    Chose(RecipientField, usize),
    /// Open an account's address book.
    OpenBook(String),
    /// Its contacts, read from the cache.
    BookLoaded(String, Vec<Contact>),
    /// The dialog's search changed.
    BookFilter(String),
    /// Write to a contact: compose, from the dialog's account.
    Write(Contact),
    CloseBook,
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
    pub(super) fn sync_contacts(&mut self, account_id: &str) -> Task<Message> {
        let Some(idx) = self.account_index(account_id) else {
            return Task::none();
        };
        let acct = &mut self.accounts[idx];
        let (Some(client), Some(cache)) = (acct.client.clone(), self.cache.clone()) else {
            return Task::none();
        };
        if acct.contacts == ContactsSyncing::Running {
            return Task::none();
        }
        acct.contacts = ContactsSyncing::Running;
        let account_id = account_id.to_owned();
        cosmic::task::future(async move {
            match contacts::sync(&client, &cache, &account_id).await {
                Ok(ContactsSync::NotOffered) => {}
                Ok(ContactsSync::Synced { books, changed }) => {
                    log::debug!("Contacts for {account_id}: {books} books, {changed} changed");
                }
                Err(e) => log::warn!("Contacts sync for {account_id} failed: {e}"),
            }
            Message::Contacts(ContactsMsg::Synced(account_id))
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
            ContactsMsg::Synced(account_id) => {
                if let Some(idx) = self.account_index(&account_id) {
                    self.accounts[idx].contacts = ContactsSyncing::Idle;
                }
                Task::none()
            }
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
            ContactsMsg::OpenBook(account_id) => self.open_book(account_id),
            ContactsMsg::BookLoaded(account_id, list) => {
                self.book_loaded(&account_id, list);
                Task::none()
            }
            ContactsMsg::BookFilter(filter) => {
                if let Some(book) = &mut self.contacts_dialog {
                    book.filter = filter;
                }
                Task::none()
            }
            ContactsMsg::Write(contact) => self.write_to(contact),
            ContactsMsg::CloseBook => {
                self.contacts_dialog = None;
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
                    RecipientField::Bcc => self.handle_draft(DraftMsg::BccChanged(filled)),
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
            RecipientField::Bcc => self.compose_draft.bcc(),
        }
    }
}

pub(crate) mod book;

pub use book::BookDialog;

#[cfg(test)]
mod tests;
