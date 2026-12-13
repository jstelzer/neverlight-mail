//! Contacts (#179, core `contacts`): each account's address books synced
//! when its folders load, one sync at a time; compose's To and Cc suggest
//! from them while typing (↑↓ pick, Enter fills in `Name <address>, `).
//! book.rs: `C`, the address book: names and addresses, filtered as typed,
//! Enter writes to one.

use crossterm::event::KeyCode;
use neverlight_mail_core::contacts::{self, Contact, ContactsSync};

use super::{App, BgResult};
use crate::compose::{ComposeField, Suggestions};

mod book;

pub use book::{BOOK_KEYS, Book, ContactsPanel};

/// How many suggestions a field shows.
const SHOWN: usize = 6;

/// An account's address book sync. Folder loads come close together at
/// startup; each starting its own would fetch every book again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ContactsSyncing {
    #[default]
    Idle,
    Running,
}

pub enum ContactsResult {
    /// An account's sync ended (logged already).
    Synced { account_idx: usize },
    /// The contacts for what was typed in `field`, the `asked`th lookup.
    Found {
        field: ComposeField,
        asked: u64,
        found: Vec<Contact>,
    },
    /// An account's whole book, for the `C` panel.
    Book {
        account_idx: usize,
        list: Vec<Contact>,
    },
}

impl App {
    /// After an account's folders load: its address books, in the
    /// background. A failure is logged, and the cached contacts stay.
    pub(super) fn spawn_sync_contacts(&mut self, account_idx: usize) {
        let acct = &mut self.accounts[account_idx];
        let Some(client) = acct.client.clone() else {
            return;
        };
        if acct.contacts == ContactsSyncing::Running {
            return;
        }
        acct.contacts = ContactsSyncing::Running;
        let account_id = acct.config.id.clone();
        let cache = self.cache.clone();
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            match contacts::sync(&client, &cache, &account_id).await {
                Ok(ContactsSync::NotOffered) => {}
                Ok(ContactsSync::Synced { books, changed }) => {
                    log::debug!("Contacts for {account_id}: {books} books, {changed} changed");
                }
                Err(e) => log::warn!("Contacts sync for {account_id} failed: {e}"),
            }
            let _ = tx.send(BgResult::Contacts(ContactsResult::Synced { account_idx }));
        });
    }

    /// To or Cc changed: look up what's being typed in it.
    pub(super) fn spawn_suggest(&mut self, field: ComposeField) {
        let Some(state) = self.compose.as_mut() else {
            return;
        };
        let typed = match field {
            ComposeField::To => contacts::typing(&state.to),
            ComposeField::Cc => contacts::typing(&state.cc),
            _ => return,
        }
        .to_owned();
        let s = &mut state.suggestions;
        s.asked += 1;
        s.field = field;
        s.shown.clear();
        s.selected = 0;
        let Some(account_id) = state.account_id.clone() else {
            return;
        };
        if typed.is_empty() {
            return;
        }
        let asked = s.asked;
        let cache = self.cache.clone();
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let found = cache
                .suggest_contacts(account_id, typed, SHOWN)
                .await
                .unwrap_or_else(|e| {
                    log::warn!("Contact lookup failed: {e}");
                    Vec::new()
                });
            let _ = tx.send(BgResult::Contacts(ContactsResult::Found {
                field,
                asked,
                found,
            }));
        });
    }

    pub(super) fn apply_contacts(&mut self, result: ContactsResult) {
        match result {
            ContactsResult::Synced { account_idx } => {
                if let Some(acct) = self.accounts.get_mut(account_idx) {
                    acct.contacts = ContactsSyncing::Idle;
                }
            }
            ContactsResult::Found {
                field,
                asked,
                found,
            } => {
                let Some(state) = self.compose.as_mut() else {
                    return;
                };
                let s = &mut state.suggestions;
                if s.asked == asked && s.field == field {
                    s.shown = found;
                    s.selected = 0;
                }
            }
            ContactsResult::Book { account_idx, list } => self.book_loaded(account_idx, list),
        }
    }

    /// A key in To or Cc while it shows suggestions: ↑↓ pick one, Enter
    /// takes it, Esc hides them. `false` for any other key, which edits as usual.
    pub(super) fn suggestion_key(&mut self, code: KeyCode) -> bool {
        let Some(state) = self.compose.as_mut() else {
            return false;
        };
        let field = state.active_field;
        let s = &mut state.suggestions;
        if s.under(field).is_empty() {
            return false;
        }
        match code {
            KeyCode::Down => s.selected = (s.selected + 1).min(s.shown.len() - 1),
            KeyCode::Up => s.selected = s.selected.saturating_sub(1),
            // Hides them; Esc again closes compose.
            KeyCode::Esc => {
                s.asked += 1;
                s.shown.clear();
            }
            KeyCode::Enter => {
                let contact = s.shown[s.selected.min(s.shown.len() - 1)].clone();
                s.asked += 1;
                s.shown.clear();
                let line = match field {
                    ComposeField::To => &mut state.to,
                    _ => &mut state.cc,
                };
                *line = contacts::complete(line, &contact);
                self.draft_edited();
            }
            _ => return false,
        }
        true
    }
}

impl App {
    /// Hide compose's suggestions, and drop any lookup still out.
    pub(super) fn hide_suggestions(&mut self) {
        if let Some(state) = self.compose.as_mut() {
            state.suggestions.asked += 1;
            state.suggestions.shown.clear();
        }
    }
}

impl Suggestions {
    /// The suggestions to show under `field`.
    pub fn under(&self, field: ComposeField) -> &[Contact] {
        match self.field == field {
            true => &self.shown,
            false => &[],
        }
    }
}

#[cfg(test)]
mod tests;
